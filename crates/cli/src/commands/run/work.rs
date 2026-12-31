//! The work of a run, from its start to the pull request a person decides on, and how its end is told.

use yw_run::{State, Step};
use yw_run_local::Trees;

use super::agent_copies;
use super::journal::Journal;
use super::journal::record::Record;
use super::lease::Lease;
use crate::context::{Connection, Context};
use crate::failure::Failure;

#[path = "account.rs"]
mod account;
#[path = "answer_note.rs"]
mod answer_note;
#[path = "attempt.rs"]
pub(in crate::commands) mod attempt;
#[path = "branch_names.rs"]
mod branch_names;
#[path = "caller.rs"]
mod caller;
#[path = "ci.rs"]
mod ci;
#[path = "ci_again.rs"]
mod ci_again;
#[path = "ci_told.rs"]
mod ci_told;
#[path = "claims.rs"]
mod claims;
#[path = "cleaning.rs"]
pub(super) mod cleaning;
#[path = "conflicts.rs"]
pub(super) mod conflicts;
#[path = "crew.rs"]
mod crew;
#[path = "deleted.rs"]
pub(super) mod deleted;
#[path = "destination.rs"]
mod destination;
#[path = "drive.rs"]
mod drive;
#[path = "forges_merge.rs"]
mod forges_merge;
#[path = "found.rs"]
mod found;
#[path = "gone_back.rs"]
mod gone_back;
#[path = "handoff.rs"]
mod handoff;
#[path = "handover.rs"]
mod handover;
#[path = "its_base.rs"]
mod its_base;
#[path = "kept_back.rs"]
mod kept_back;
#[path = "layout.rs"]
mod layout;
#[path = "left_standing.rs"]
mod left_standing;
#[path = "legacy_review.rs"]
mod legacy_review;
#[path = "limits.rs"]
mod limits;
#[path = "looked_over.rs"]
mod looked_over;
#[path = "lost_claim.rs"]
mod lost_claim;
#[path = "means.rs"]
mod means;
#[path = "new_base.rs"]
mod new_base;
#[path = "open_pull.rs"]
mod open_pull;
#[path = "opened.rs"]
pub(super) mod opened;
#[path = "ordered.rs"]
mod ordered;
#[path = "passing.rs"]
mod passing;
#[path = "policy.rs"]
mod policy;
#[path = "prepare.rs"]
mod prepare;
#[path = "printed.rs"]
pub(super) mod printed;
#[path = "publication.rs"]
mod publication;
#[path = "questions.rs"]
mod questions;
#[path = "readiness.rs"]
mod readiness;
#[path = "refusals.rs"]
mod refusals;
#[path = "rescue.rs"]
mod rescue;
#[path = "resume.rs"]
mod resume;
#[path = "reviewed.rs"]
mod reviewed;
#[path = "saved.rs"]
mod saved;
#[path = "settled_claims.rs"]
mod settled_claims;
#[path = "start.rs"]
mod start;
#[path = "status.rs"]
mod status;
#[path = "stepping.rs"]
mod stepping;
#[path = "stop.rs"]
mod stop;
#[path = "taken_tree.rs"]
mod taken_tree;
#[path = "taken_up.rs"]
mod taken_up;
#[path = "taken_words.rs"]
mod taken_words;
#[path = "telling.rs"]
mod telling;
#[path = "told_apart.rs"]
mod told_apart;
#[path = "tree.rs"]
mod tree;
#[path = "watch.rs"]
mod watch;

use claims::release_primary;
pub(super) use destination::GH;
use handover::hand_over;
use layout::run_trees;
pub(super) use layout::runs_root;
pub(super) use means::{BaseIsOf, base_is_of, checkout_here, lacks_its_base};
pub(super) use ordered::{go_on_as_ordered, stop_as_ordered};
use passing::give_back_or_owe;
pub(super) use passing::{give_back_later, owes_it_back};
pub(super) use policy::is_reviewed;
pub(super) use questions::answer;
use questions::{ask, lift_question};
pub(super) use readiness::{Ready, ready};
use rescue::rescue_work;
pub(super) use resume::{Aim, resume};
use reviewed::reconcile_review;
use saved::checkpoint;
pub(super) use start::{PullChoice, Start, new_key, offered_here, start};
pub(super) use status::status;
use stepping::settle;
pub(super) use stop::stop;
pub(super) use telling::describe;
use tree::{pooled, release_tree};
pub(super) use watch::{Patience, watch};

/// Ends an open run that no process is at by `step`, and lets go of what it holds.
async fn end_here(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    step: Step,
    ctx: &Context,
) -> Result<(), Failure> {
    record.interrupt_stage();
    if record.progress.run.state().is_open() {
        record.progress.run = settle(&record.progress.run, step);
        record.told = false;
        checkpoint(journal, record)?;
    }
    let trees = run_trees(record);
    tell(connection, &trees, journal, record, ctx).await?;
    agent_copies::clear(journal, record);
    checkpoint(journal, record)
}

/// Tells the server how the run's work ended, and lets its tree go, keeping its branch.
async fn tell(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    match record.progress.run.state().clone() {
        State::WaitingForAnswer(questions) => {
            if let Err(failure) = ask(connection, journal, record, &questions).await {
                tracing::debug!(
                    code = failure.code,
                    "the questions could not be put on the item"
                );
                journal.note("question_handoff_pending");
            }
            Ok(())
        }
        State::WaitingForPerson(pull_request) => {
            left_standing::leave_standing(connection, trees, journal, record, false, ctx).await?;
            give_back_or_owe(connection, journal, record).await;
            if record.publication.is_some() {
                return release_tree(connection, trees, journal, record, ctx).await;
            }
            reconcile_review(connection, journal, record, &pull_request).await
        }
        State::Answered => {
            hand_over(connection, journal, record).await?;
            tell_end(connection, trees, journal, record, ctx).await
        }
        State::Failed(_) | State::Stopped => {
            tell_end(connection, trees, journal, record, ctx).await
        }
        State::Preparing
        | State::Implementing(_)
        | State::Checking
        | State::Reviewing
        | State::Publishing
        | State::Rechecking
        | State::LookingOver
        | State::WaitingForCi(_)
        | State::Merged(_)
        | State::Rejected(_) => Ok(()),
    }
}

async fn tell_end(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    rescue_work(connection, trees, journal, record, ctx).await?;
    // A crash can land after the server granted the hold but before we saved its receipt.
    if pooled(record)
        && record.lease.is_none()
        && record.progress.run.workplace().is_none()
        && let Some(session) = record.claim_session
    {
        Lease::release_unrecorded(
            connection,
            ctx,
            &record.checkout,
            session,
            record.item(),
            record.progress.run.key(),
        )
        .await?;
    }
    if !record.told {
        lift_question(connection, journal, record, "ended").await?;
        if record.taken_on.is_some() {
            give_back_or_owe(connection, journal, record).await;
        } else {
            release_primary(connection, record).await?;
        }
        record.claim_in_flight = false;
        record.told = true;
        checkpoint(journal, record)?;
    }
    release_tree(connection, trees, journal, record, ctx).await
}

#[cfg(test)]
#[path = "begun_tests.rs"]
mod begun_tests;
#[cfg(test)]
#[path = "told_tests.rs"]
mod told_tests;
