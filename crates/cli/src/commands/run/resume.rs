//! Going on with a run where it stopped.

use yw_run::{RunKey, State};

use super::super::agent_copies;
use super::super::agents::programs;
use super::super::journal::Journal;
use super::super::order::Carrying;
use super::super::settings::usable_file;
use super::caller::Caller;
use super::claims::claim_held_up;
use super::crew::{Crew, Team};
use super::drive::drive;
use super::layout::checkout_of;
use super::looked_over::gone_on_with;
use super::open_pull::Taking;
use super::policy::{
    check_recorded_worktree, is_reviewed, pin_policy, require_recorded_worktree, saved_settings,
    wait_as_now,
};
use super::questions::what_is_asked;
use super::reviewed::reconcile_review;
use super::saved::{checkpoint, lock_run, principal, read};
use super::stop::stop_on_signals;
use super::taken_up::ended_on_standing;
use super::telling::{at_rest, line};
use super::tree::pooled;
use super::{ci, handoff, taken_up};
use crate::context::Context;
use crate::failure::Failure;

/// What a run goes on for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    /// The work it stopped at, or what its person said since.
    GoOn,
    /// What its base got since the work began, brought into its branch.
    BringInBase,
}

/// Goes on with the run `key` where it stopped, for this `aim`, as somebody typed or as an `order`
/// asks.
///
/// # Errors
/// A [`Failure`] when there is no such run, or it cannot go on.
pub async fn resume(
    key: &RunKey,
    aim: Aim,
    order: Option<&Carrying>,
    ctx: &Context,
) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let driving = lock_run(&connection, &journal, key).await?;
    let mut record = read(&journal, key)?;
    agent_copies::clear(&journal, &record);
    require_recorded_worktree(&record)?;
    if aim == Aim::BringInBase
        && (record.publication.is_none()
            || !matches!(record.progress.run.state(), State::WaitingForPerson(_)))
    {
        return Err(Failure::refused(
            "run_has_its_branch",
            format!(
                "{}. The base is brought into its branch only while its pull request waits for you.",
                at_rest(&record)
            ),
        ));
    }
    if record.publication.is_some() {
        if handoff::clear_handoff_pending(&mut record) {
            checkpoint(&journal, &record)?;
        }
        if !matches!(
            record.progress.run.state(),
            State::Merged(_) | State::Rejected(_)
        ) {
            let current = usable_file(&checkout_of(&record)?)?.settings;
            wait_as_now(&mut record, &current);
            checkpoint(&journal, &record)?;
        }
        let (stop, _signals) = stop_on_signals(&journal);
        driving.stops_by(&stop);
        let caller = Caller { stop, order };
        let with = Taking {
            connection: &connection,
            journal: &journal,
            stop: &caller.stop,
            ctx,
        };
        let taken = taken_up::take_up(with, &mut record, aim).await;
        // What the run cannot work on keeps it from nothing else it still owes the pull request.
        let refused = match taken {
            Ok(Some(team)) => {
                return drive(&connection, &journal, record, team, ctx, &caller).await;
            }
            Ok(None) => None,
            Err(failure) => {
                caller.refused(&failure, ctx);
                Some(failure)
            }
        };
        // Pictures were copied to see whether the run can work on what was said.
        agent_copies::clear(&journal, &record);
        let tree_remains = if pooled(&record) {
            record.lease.is_some()
        } else {
            record
                .progress
                .run
                .workplace()
                .is_some_and(|place| place.tree.exists())
        };
        if !record.cleanup_pending
            && !tree_remains
            && !handoff::label_pending(&record)
            && record.text_of.is_empty()
            && !ci::due(&record)
            && (matches!(
                record.progress.run.state(),
                State::Merged(_) | State::Rejected(_)
            ) || handoff::handoffs_complete(&record))
        {
            if let Some(refused) = refused {
                return Err(refused);
            }
            println!("{}: there is nothing to go on with.", at_rest(&record));
            return Ok(());
        }
        let settings = record
            .policy
            .as_ref()
            .map(|policy| policy.settings.clone())
            .ok_or_else(|| {
                Failure::refused(
                    "run_policy_missing",
                    "The publication has no recorded run policy.",
                )
            })?;
        claim_held_up(&connection, &journal, &mut record, ctx).await?;
        journal.note("resumed");
        let team = Team::new(settings, None);
        drive(&connection, &journal, record, team, ctx, &caller).await?;
        return refused.map_or(Ok(()), Err);
    }
    if let State::WaitingForPerson(pull) = record.progress.run.state().clone()
        && !ended_on_standing(&record)
    {
        reconcile_review(&connection, &journal, &mut record, &pull).await?;
        println!("{}", line(&record));
        return Ok(());
    }
    let state = record.progress.run.state().clone();
    if !state.is_open() && record.told && !record.cleanup_pending && !ended_on_standing(&record) {
        println!("{}: there is nothing to go on with.", at_rest(&record));
        return Ok(());
    }
    let dirs = checkout_of(&record)?;
    let settings = saved_settings(&mut record, &dirs)?;
    let programs = (state.is_open() && record.progress.run.limit_before_work().is_none())
        .then(|| programs(&settings, is_reviewed(&record), ctx))
        .transpose()?;
    pin_policy(&journal, &mut record, &settings, programs.as_ref())?;
    if matches!(record.progress.run.state(), State::WaitingForAnswer(_)) && record.told {
        println!("Run {key} waits for your answer.");
        print!("{}", what_is_asked(&record).unwrap_or_default());
        return Ok(());
    }
    let crew = programs
        .map(|programs| Crew::now(programs, &record, &settings, ctx))
        .transpose()?;
    claim_held_up(&connection, &journal, &mut record, ctx).await?;
    journal.note("resumed");
    let (stop, _signals) = stop_on_signals(&journal);
    driving.stops_by(&stop);
    let caller = Caller { stop, order };
    let team = gone_on_with(Team::new(settings, crew), &journal, &mut record, ctx)?;
    drive(&connection, &journal, record, team, ctx, &caller).await
}
