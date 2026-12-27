//! Going on with a run where it stopped.

use yw_run::{RunKey, State};

use super::super::agents::programs;
use super::super::diagnostics::usable_file;
use super::super::item_files;
use super::super::journal::Journal;
use super::super::order::Carrying;
use super::claims::claim_held_up;
use super::drive::drive;
use super::policy::{
    check_recorded_worktree, pin_policy, require_recorded_worktree, saved_settings, wait_as_now,
};
use super::questions::how_to_answer;
use super::reviewed::reconcile_review;
use super::stop::stop_on_signals;
use super::telling::line;
use super::tree::pooled;
use super::{
    Caller, checkout_of, checkpoint, ci, ended_on_standing, handoff, is_reviewed, lock_run,
    principal, read, taken_up,
};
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
    let _driving = lock_run(&connection, &journal, key).await?;
    let mut record = read(&journal, key)?;
    item_files::clear(&journal, &record);
    require_recorded_worktree(&record)?;
    if aim == Aim::BringInBase
        && (record.publication.is_none()
            || !matches!(record.progress.run.state(), State::WaitingForPerson(_)))
    {
        return Err(Failure::refused(
            "run_has_its_branch",
            format!(
                "Run {key} is {}. The base is brought into its branch only while its pull request waits for you.",
                record.progress.run.state().name()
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
        let caller = Caller { stop, order };
        let taken =
            taken_up::take_up(&connection, &journal, &mut record, aim, &caller.stop, ctx).await;
        // What the run cannot work on keeps it from nothing else it still owes the pull request.
        let refused = match taken {
            Ok(Some((settings, programs))) => {
                let work = Some(programs);
                return drive(&connection, &journal, record, &settings, work, ctx, &caller).await;
            }
            Ok(None) => None,
            Err(failure) => {
                caller.refused(&failure, ctx);
                Some(failure)
            }
        };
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
            println!(
                "Run {key} is {}: there is nothing to go on with.",
                record.progress.run.state().name()
            );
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
        drive(&connection, &journal, record, &settings, None, ctx, &caller).await?;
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
        println!(
            "Run {key} is {}: there is nothing to go on with.",
            state.name()
        );
        return Ok(());
    }
    let dirs = checkout_of(&record)?;
    let settings = saved_settings(&mut record, &dirs)?;
    let programs = (state.is_open() && record.progress.run.limit_before_work().is_none())
        .then(|| programs(&settings, is_reviewed(&record), ctx))
        .transpose()?;
    pin_policy(&journal, &mut record, &settings, programs.as_ref())?;
    if matches!(record.progress.run.state(), State::WaitingForAnswer(_)) && record.told {
        println!("Run {key} waits for your answer. {}", how_to_answer(key));
        return Ok(());
    }
    claim_held_up(&connection, &journal, &mut record, ctx).await?;
    journal.note("resumed");
    let (stop, _signals) = stop_on_signals(&journal);
    let caller = Caller { stop, order };
    drive(
        &connection,
        &journal,
        record,
        &settings,
        programs,
        ctx,
        &caller,
    )
    .await
}
