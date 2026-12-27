//! What the agent of a run asks its person: put on the item, answered here, and taken off it again.

use std::sync::atomic::Ordering;

use yw_client::api::{HoldRecorded, ReasonRequest, RunNoteKind};
use yw_domain::item::NoteText;
use yw_run::{Questions, RunKey, State, Step};
use yw_run_local::Trees;

use super::super::agents::programs;
use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::claims::{begin_claim, claim, remember_claim};
use super::destination::checked_work_forge;
use super::drive::drive;
use super::policy::{
    check_recorded_worktree, pin_policy, require_recorded_worktree, saved_settings,
};
use super::stop::stop_on_signals;
use super::tree::confirm_slot;
use super::{
    Caller, broken, checkout_of, checkpoint, is_reviewed, limit_reached, lock_run, principal, read,
    runs_root, settle,
};
use crate::context::{Connection, Context};
use crate::failure::{Failure, Kind};

/// Answers what run `key`'s agent asked, in `answer` (`-` reads it from standard input), and goes
/// on with the run.
///
/// # Errors
/// A [`Failure`] when the run asks nothing, the answer is empty or too long, or the server cannot
/// be reached.
pub async fn answer(key: &RunKey, answer: String, ctx: &Context) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let answer = if answer == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin().lock(), &mut text).map_err(|_| {
            Failure::config(
                "no_answer",
                "The answer could not be read from standard input.",
            )
        })?;
        text
    } else {
        answer
    };
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let _driving = lock_run(&connection, &journal, key).await?;
    let record = read(&journal, key)?;
    let (stop, _signals) = stop_on_signals(&journal);
    let caller = Caller { stop, order: None };
    answer_record(&connection, &journal, record, answer, ctx, &caller).await
}

pub(super) async fn answer_record(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    answer: String,
    ctx: &Context,
    caller: &Caller<'_>,
) -> Result<(), Failure> {
    let key = record.progress.run.key().clone();
    let answer = answer.trim().to_owned();
    let invalid_answer = || {
        Failure::config(
            "invalid_answer",
            format!(
                "An answer is 1 to {} characters.",
                NoteText::LONGEST - "Answer to run :\n".len() - key.as_str().len()
            ),
        )
    };
    if answer.is_empty() {
        return Err(invalid_answer());
    }
    let note = NoteText::parse(&format!("Answer to run {key}:\n{answer}"))
        .map_err(|_| invalid_answer())?;
    require_recorded_worktree(&record)?;
    if !matches!(record.progress.run.state(), State::WaitingForAnswer(_)) {
        return Err(Failure::refused(
            "nothing_asked",
            format!(
                "Run {key} asks nothing: it is {}.",
                record.progress.run.state().name().replace('_', " ")
            ),
        ));
    }
    if caller.stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let dirs = checkout_of(&record)?;
    let settings = saved_settings(&mut record, &dirs)?;
    let reached = record.progress.run.limit_before_agent();
    let programs = reached
        .is_none()
        .then(|| programs(&settings, is_reviewed(&record), ctx))
        .transpose()?;
    pin_policy(journal, &mut record, &settings, programs.as_ref())?;
    if let Some(limit) = reached {
        record.remote_answer = None;
        record.progress.run = settle(&record.progress.run, limit_reached(limit));
        record.told = false;
        checkpoint(journal, &record)?;
        return drive(connection, journal, record, &settings, None, ctx, caller).await;
    }
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    checked_work_forge(&trees, &settings, &record)?;
    confirm_slot(connection, ctx, &record).await?;
    let item = record.item();
    connection
        .client
        .note_run_turn(
            item,
            key.as_str(),
            record.progress.run.asked(),
            RunNoteKind::Answer,
            note.as_str(),
        )
        .await
        .map_err(|error| connection.failed(error))?;
    lift_question(connection, journal, &mut record, "was answered").await?;
    let session = begin_claim(connection, journal, &mut record).await?;
    let step = match claim(connection, &record, session).await {
        Ok(claimed) => {
            remember_claim(connection, &mut record, claimed).await?;
            Step::Answered(answer)
        }
        // The server gave no decision. The run goes on waiting, so the same answer can be given
        // again once the server is back, and a watcher gives the one it saved.
        Err(failure) if failure.kind == Kind::Unreachable => return Err(failure),
        Err(failure) => {
            tracing::debug!(code = failure.code, "the item could not be claimed again");
            broken("the item could not be claimed again".to_owned())
        }
    };
    record.remote_answer = None;
    record.progress.run = settle(&record.progress.run, step);
    record.told = false;
    checkpoint(journal, &record)?;
    drive(
        connection, journal, record, &settings, programs, ctx, caller,
    )
    .await
}

/// The command that answers run `key`.
pub(super) fn how_to_answer(key: &RunKey) -> String {
    format!(
        "Answer with yw run answer {key} \"<your answer>\", or stop the run with yw run stop {key}."
    )
}

/// Puts the agent's questions on the item, as a note, and holds the item for a person meanwhile,
/// so that it leaves everybody's ready list. The claim and the tree stay.
pub(super) async fn ask(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    questions: &Questions,
) -> Result<(), Failure> {
    if record.hold.is_some() {
        return Ok(());
    }
    let run = &record.progress.run;
    let (key, item, turn) = (run.key(), run.item(), run.asked());
    let note = questions.note(key, turn);
    connection
        .client
        .note_run_turn(item, key.as_str(), turn, RunNoteKind::Question, &note)
        .await
        .map_err(|error| connection.failed(error))?;
    let result = connection
        .client
        .hold_run_question(item, key.as_str(), turn)
        .await
        .map_err(|error| connection.failed(error))?;
    let HoldRecorded::Hold { hold, .. } = result else {
        return Err(question_unconfirmed());
    };
    record.hold = Some(hold.id);
    checkpoint(journal, record)
}

pub(super) async fn lift_question(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    action: &str,
) -> Result<(), Failure> {
    let run = &record.progress.run;
    let item = run.item();
    let reason = ReasonRequest {
        reason: format!("Run {} {action}", run.key()),
    };
    if record.hold.is_none() && run.asked() > 0 {
        record.hold = connection
            .client
            .find_run_question_hold(item, run.key().as_str(), run.asked())
            .await
            .map_err(|error| connection.failed(error))?;
        if record.hold.is_some() {
            checkpoint(journal, record)?;
        }
    }
    if let Some(hold) = record.hold {
        if let Err(error) = connection.client.lift(item, hold, &reason).await
            && error.code() != "hold_not_found"
        {
            journal.note("question_hold_lift_pending");
            return Err(connection.failed(error));
        }
        record.hold = None;
        checkpoint(journal, record)?;
    }
    Ok(())
}

fn question_unconfirmed() -> Failure {
    Failure::refused(
        "question_handoff_unconfirmed",
        "The run cannot confirm its question note or hold. Inspect the item before retrying.",
    )
}
