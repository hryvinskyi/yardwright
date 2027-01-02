//! Going on with a run where it stopped.

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{AsItIs, RunKey, State};

use super::super::agent_copies;
use super::super::journal::Journal;
use super::super::order::Carrying;
use super::super::settings::usable_file;
use super::caller::Caller;
use super::claims::{claim_held_up, verify_answered_claims};
use super::cleaning::tidy_places;
use super::crew::{Crew, RunPrograms, Team};
use super::drive::drive;
use super::layout::checkout_of;
use super::left_standing::ended_on_standing;
use super::looked_over::gone_on_with;
use super::open_pull::Taking;
use super::policy::{
    check_recorded_worktree, pin_policy, require_recorded_worktree, saved_settings, wait_as_now,
};
use super::questions::{answer_record, is_the_end, what_is_asked};
use super::reviewed::reconcile_review;
use super::saved::{checkpoint, lock_run, principal, read};
use super::stop::stop_on_signals;
use super::telling::{at_rest, line};
use super::told_apart::{to_go_on_from, to_retarget};
use super::tree::pooled;
use super::{ci, handoff, taken_up};
use crate::context::Context;
use crate::failure::Failure;

/// What a run goes on for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aim {
    /// The work it stopped at, or what its person said since.
    GoOn,
    /// What its base got since the work began, brought into its branch.
    BringInBase,
    /// The work it left on its branch, judged as it is and put on its pull request.
    Publish,
    /// Another base for its pull request, or the one that others gave it.
    Retarget {
        /// The branch on the forge.
        base: BranchName,
    },
    /// The commits that others put on its branch, as far as the one their person agrees to.
    GoOnFrom {
        /// That commit, by its full name: a short one can come to stand for another.
        commit: CommitSha,
    },
}

impl Aim {
    /// What the run is to do, and how its person says what that waits for.
    const fn told(&self) -> &'static str {
        match self {
            Self::GoOn => "It goes on",
            Self::BringInBase => "The base is brought into its branch",
            Self::Publish => "What it left is published",
            Self::Retarget { .. } => "Its pull request gets another base",
            Self::GoOnFrom { .. } => "It goes on from the commits of others",
        }
    }

    /// The command that has run `key` go on for it.
    pub(super) fn command(&self, key: &RunKey) -> String {
        match self {
            Self::GoOn => format!("yw run resume {key}"),
            Self::BringInBase => format!("yw run bring-in-base {key}"),
            Self::Publish => format!("yw run publish {key}"),
            Self::Retarget { base } => to_retarget(key, base),
            Self::GoOnFrom { commit } => to_go_on_from(key, commit),
        }
    }

    /// Whether it is about the open pull request, whatever the person said to the agent.
    pub(super) const fn is_about_the_pull(&self) -> bool {
        match self {
            Self::GoOn => false,
            Self::BringInBase | Self::Publish | Self::Retarget { .. } | Self::GoOnFrom { .. } => {
                true
            }
        }
    }

    /// Whether the branch is judged as it is for it, before any agent works on it.
    pub(super) const fn judges(&self) -> Option<AsItIs> {
        match self {
            Self::GoOn | Self::BringInBase => None,
            Self::Publish => Some(AsItIs::OrNotAtAll),
            Self::Retarget { .. } | Self::GoOnFrom { .. } => Some(AsItIs::OrMended),
        }
    }
}

/// Goes on with the run `key` where it stopped, for this `aim`, as somebody typed or as an `order`
/// asks.
///
/// # Errors
/// A [`Failure`] when there is no such run, or it cannot go on.
pub async fn resume(
    key: &RunKey,
    aim: &Aim,
    order: Option<&Carrying>,
    ctx: &Context,
) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let driving = lock_run(&connection, &journal, key).await?;
    let mut record = read(&journal, key)?;
    agent_copies::clear(&journal, &record);
    tidy_places(&journal, &record, ctx);
    require_recorded_worktree(&record)?;
    if aim.is_about_the_pull()
        && (record.publication.is_none()
            || !matches!(record.progress.run.state(), State::WaitingForPerson(_)))
    {
        return Err(Failure::refused(
            "run_has_its_branch",
            format!(
                "{}. {} only while its pull request waits for you.",
                at_rest(&record),
                aim.told()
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
        // What the run cannot work on keeps it from nothing else it still owes the pull request, unless
        // its person asked for one thing there: they hear at once that it is not done.
        if aim.is_about_the_pull()
            && let Some(refused) = refused
        {
            return Err(refused);
        }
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
            && handoff::due_text(&record).is_none()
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
    if let Some(answer) = record.saved_answer().map(|saved| saved.text.clone()) {
        // An answer that ends the run leads to no work, so nobody else's claim is in its way.
        if !is_the_end(&record.progress.run, answer.trim()) {
            verify_answered_claims(&connection, &record, &aim.command(key)).await?;
        }
        let (stop, _signals) = stop_on_signals(&journal);
        driving.stops_by(&stop);
        let caller = Caller { stop, order };
        return answer_record(&connection, &journal, record, answer, ctx, &caller).await;
    }
    let state = record.progress.run.state().clone();
    if !state.is_open() && record.told && !record.cleanup_pending && !ended_on_standing(&record) {
        println!("{}: there is nothing to go on with.", at_rest(&record));
        return Ok(());
    }
    let dirs = checkout_of(&record)?;
    let settings = saved_settings(&mut record, &dirs)?;
    let programs = (state.is_open() && record.progress.run.limit_before_work().is_none())
        .then(|| RunPrograms::of_begun(&record, &settings, ctx))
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
