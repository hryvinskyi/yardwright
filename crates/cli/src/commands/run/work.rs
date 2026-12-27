//! The work of a run, from its start to the pull request a person decides on: what its parts share, and
//! how its end is told.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use yw_client::git_dirs::GitDirs;
use yw_client::private_file::Principal;
use yw_run::{Failure as RunFailure, Limit, Run, RunKey, Spent, State, Step};
use yw_run_local::{Stage, StageEvent, StageMetric, Trees};

use super::item_files;
use super::journal::Journal;
use super::journal::envelope::Unread;
use super::journal::record::Record;
use super::lease::Lease;
use super::order::{Carrying, Refusal, places};
use super::report::ReportedWork;
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// The program a run reaches GitHub through, as the person signed in to it.
const GH: &str = "gh";

#[path = "account.rs"]
mod account;
#[path = "answer_note.rs"]
mod answer_note;
#[path = "ci.rs"]
mod ci;
#[path = "claims.rs"]
mod claims;
#[path = "destination.rs"]
mod destination;
#[path = "drive.rs"]
mod drive;
#[path = "found.rs"]
mod found;
#[path = "handoff.rs"]
mod handoff;
#[path = "handover.rs"]
mod handover;
#[path = "legacy_review.rs"]
mod legacy_review;
#[path = "means.rs"]
mod means;
#[path = "opened.rs"]
pub(super) mod opened;
#[path = "ordered.rs"]
mod ordered;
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
#[path = "rescue.rs"]
mod rescue;
#[path = "resume.rs"]
mod resume;
#[path = "reviewed.rs"]
mod reviewed;
#[path = "start.rs"]
mod start;
#[path = "status.rs"]
mod status;
#[path = "stop.rs"]
mod stop;
#[path = "taken_up.rs"]
mod taken_up;
#[path = "telling.rs"]
mod telling;
#[path = "tree.rs"]
mod tree;
#[path = "watch.rs"]
mod watch;

use claims::release_primary;
use handover::hand_over;
pub(super) use means::{Ready, checkout_here, ready};
pub(super) use ordered::{go_on_as_ordered, stop_as_ordered};
pub(super) use questions::answer;
use questions::{ask, lift_question};
use rescue::rescue_work;
pub(super) use resume::{Aim, resume};
use reviewed::reconcile_review;
pub(super) use start::{Start, new_key, start};
pub(super) use status::status;
pub(super) use stop::stop;
pub(super) use telling::describe;
use tree::{pooled, release_tree};
pub(super) use watch::{Patience, watch};

/// Who had a run worked on, as far as its work heeds them.
struct Caller<'a> {
    /// Set when somebody asks for the work to stop.
    stop: Arc<AtomicBool>,
    /// The order the work carries out, when it does.
    order: Option<&'a Carrying>,
}

impl Caller<'_> {
    /// Says that the run is at its work, to whoever ordered that.
    fn begun(&self) {
        if let Some(order) = self.order {
            order.begun();
        }
    }

    /// Says that what was asked for is not done, whatever else the process goes on with.
    fn refused(&self, failure: &Failure, ctx: &Context) {
        if let Some(order) = self.order {
            order.refused(Refusal::of(failure, &places(ctx)));
        }
    }
}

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
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    tell(connection, &trees, journal, record, ctx).await?;
    item_files::clear(journal, record);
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
            match ask(connection, journal, record, &questions).await {
                Ok(()) => record.told = true,
                Err(failure) => {
                    tracing::debug!(
                        code = failure.code,
                        "the questions could not be put on the item"
                    );
                    journal.note("question_handoff_pending");
                }
            }
            Ok(())
        }
        State::WaitingForPerson(pull_request) => {
            taken_up::leave_standing(connection, trees, journal, record, ctx).await?;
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
        release_primary(connection, record).await?;
        record.claim_in_flight = false;
        record.told = true;
        checkpoint(journal, record)?;
    }
    release_tree(connection, trees, journal, record, ctx).await
}

/// Whether another agent judges the work of the run, as the pipeline it began with says.
fn is_reviewed(record: &Record) -> bool {
    record.progress.run.pipeline().has_review()
}

/// Whether work on the run's open pull request ended before it was published.
fn ended_on_standing(record: &Record) -> bool {
    record.standing.is_some()
        && record.publication.is_none()
        && matches!(record.progress.run.state(), State::WaitingForPerson(_))
}

/// The run after `step`; a step its state cannot take ends it.
fn settle(run: &Run, step: Step) -> Run {
    stepped(run, step, Spent::default())
}

fn stepped(run: &Run, step: Step, spent: Spent) -> Run {
    match run.after(step, spent) {
        Ok(next) => next,
        Err(refused) => run
            .after(
                Step::Failed(RunFailure::Broken(refused.to_string())),
                Spent::default(),
            )
            .unwrap_or_else(|_| run.clone()),
    }
}

fn broken(why: String) -> Step {
    Step::Failed(RunFailure::Broken(why))
}

fn limit_reached(limit: Limit) -> Step {
    Step::Failed(RunFailure::Limit(limit))
}

async fn lock_run(
    connection: &Connection,
    journal: &Journal,
    key: &RunKey,
) -> Result<ReportedWork, Failure> {
    ReportedWork::take_in_turn(connection, journal)
        .await
        .map_err(|error| unwritable(key, &error))?
        .ok_or_else(|| driven(key, journal.driver()))
}

fn checkpoint(journal: &Journal, record: &Record) -> Result<(), Failure> {
    journal
        .write(record)
        .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    journal.note(&describe(record));
    Ok(())
}

fn begin_stage(
    journal: &Journal,
    record: &mut Record,
    stage: Stage,
) -> Result<(StageMetric, Instant), Failure> {
    let metric = StageMetric::started(stage, record.progress.run.fixes(), None);
    record.stage(StageEvent::Started(metric.clone()));
    journal
        .write(record)
        .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    Ok((metric, Instant::now()))
}

fn checkout_of(record: &Record) -> Result<GitDirs, Failure> {
    GitDirs::at(&record.checkout).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            format!(
                "The checkout of run {}, {}, is gone.",
                record.progress.run.key(),
                record.checkout.display()
            ),
        )
    })
}

/// Where the trees of a checkout's runs lie: beside it, as `<checkout>-runs`.
fn runs_root(checkout: &Path) -> PathBuf {
    let mut name = checkout
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push("-runs");
    checkout.with_file_name(name)
}

fn read(journal: &Journal, key: &RunKey) -> Result<Record, Failure> {
    journal.read().map_err(|unread| match unread {
        Unread::Newer(newer) => newer.refusal(),
        Unread::Broken(error) if error.kind() == std::io::ErrorKind::NotFound => no_run(key),
        Unread::Broken(error) => Failure::config(
            "unreadable_run",
            sentence(&format!("run {} cannot be read: {error}", key.as_str())),
        ),
    })
}

fn driven(key: &RunKey, process: Option<u32>) -> Failure {
    let by = process.map_or_else(
        || "another process".to_owned(),
        |id| format!("process {id}"),
    );
    Failure::refused(
        "run_at_work",
        format!("Run {key} is at work in {by}; yw run stop {key} stops it."),
    )
}

fn no_run(key: &RunKey) -> Failure {
    Failure::config(
        "no_such_run",
        format!(
            "There is no run {} on this machine; yw run status lists them.",
            key.as_str()
        ),
    )
}

fn unwritable(key: &RunKey, error: &std::io::Error) -> Failure {
    Failure::config(
        "unwritable_run",
        sentence(&format!(
            "run {} cannot be written down: {error}",
            key.as_str()
        )),
    )
}

fn principal(ctx: &Context) -> Principal {
    Principal::from_env(&|name| ctx.var(name))
}

#[cfg(test)]
#[path = "told_tests.rs"]
mod told_tests;
