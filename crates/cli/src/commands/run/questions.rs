//! What the agent of a run asks its person: put on the item, answered here, and taken off it again.

use std::sync::atomic::Ordering;

use yw_client::api::{HoldRecorded, ReasonRequest, RunNoteKind};
use yw_domain::item::NoteText;
use yw_run::{Questions, Run, RunKey, Spent, State, Step};

use super::super::journal::Journal;
use super::super::journal::record::{Record, RemoteAnswer};
use super::answer_note::put_answer;
use super::caller::Caller;
use super::claims::{begin_claim, claim, remember_claim};
use super::crew::{Crew, RunPrograms, Team};
use super::destination::checked_work_forge;
use super::drive::drive;
use super::layout::{checkout_of, run_trees};
use super::policy::{
    check_recorded_worktree, pin_policy, require_recorded_worktree, saved_settings,
};
use super::refusals::unwritable;
use super::resume::Aim;
use super::saved::{checkpoint, lock_run, principal, read};
use super::stepping::{limit_reached, settle};
use super::stop::stop_on_signals;
use super::tree::confirm_slot;
use crate::context::{Connection, Context};
use crate::failure::{Failure, Kind, sentence};

#[path = "questions/wording.rs"]
mod wording;

pub(super) use wording::{said_at_the_end, what_is_asked};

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
    let driving = lock_run(&connection, &journal, key).await?;
    let record = read(&journal, key)?;
    let (stop, _signals) = stop_on_signals(&journal);
    driving.stops_by(&stop);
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
    // Consent to the last answer ends the run: no agent works on, so nothing an agent needs is asked for.
    let ends = is_the_end(&record.progress.run, &answer);
    let reached = if ends {
        None
    } else {
        record.progress.run.limit_before_agent()
    };
    let programs = (!ends && reached.is_none())
        .then(|| RunPrograms::of_begun(&record, &settings, ctx))
        .transpose()?;
    pin_policy(journal, &mut record, &settings, programs.as_ref())?;
    let crew = programs
        .map(|programs| Crew::now(programs, &record, &settings, ctx))
        .transpose()?;
    if let Some(limit) = reached {
        record.remote_answer = None;
        record.progress.run = settle(&record.progress.run, limit_reached(limit));
        record.told = false;
        checkpoint(journal, &record)?;
        let team = Team::new(settings, None);
        return drive(connection, journal, record, team, ctx, caller).await;
    }
    if !ends {
        if record.progress.run.may_work() {
            let trees = run_trees(&record);
            checked_work_forge(&trees, &settings, &record)?;
        }
        confirm_slot(connection, ctx, &record).await?;
    }
    if record.progress.run.asks_about_its_answer() {
        // Whoever answers here may do so before the server took what they answer.
        put_answer(connection, journal, &mut record).await?;
    }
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
    // Nobody is asked again once the hold is lifted, so the answer has to outlive this process. Until its
    // note was taken, another one could still be given on the board.
    record.remote_answer = Some(RemoteAnswer {
        turn: record.progress.run.asked(),
        text: answer.clone(),
    });
    checkpoint(journal, &record)?;
    let step = taken(connection, journal, &mut record, answer, ends)
        .await
        .map_err(|failure| kept(&key, failure))?;
    record.remote_answer = None;
    record.progress.run = settle(&record.progress.run, step);
    record.told = false;
    checkpoint(journal, &record)?;
    let team = Team::new(settings, crew);
    drive(connection, journal, record, team, ctx, caller).await
}

/// The step that `answer` makes once its note is on the item and it is saved: the question is taken off the
/// item, and the item is claimed again unless the run `ends` with it.
async fn taken(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    answer: String,
    ends: bool,
) -> Result<Step, Failure> {
    lift_question(connection, journal, record, "was answered").await?;
    if ends {
        return Ok(Step::Answered(answer));
    }
    claimed_again(connection, journal, record, answer).await
}

/// The `failure` of run `key` after its answer was saved, with the command that goes on with it. What
/// is in its way can also stay for good, as an item that somebody closed does.
fn kept(key: &RunKey, failure: Failure) -> Failure {
    let again = Aim::GoOn.command(key);
    let way = if failure.kind == Kind::Unreachable {
        format!("{again} goes on with it.")
    } else {
        format!(
            "once nothing is in its way, {again} goes on with it, and yw run stop {key} ends it."
        )
    };
    Failure {
        message: format!("{} The answer is saved: {way}", sentence(&failure.message)),
        ..failure
    }
}

/// Whether nothing is left to do in `run` after `answer`, as its person's consent to the last thing it said
/// is. One whose pull request is open waits for what happens to that.
pub(super) fn is_the_end(run: &Run, answer: &str) -> bool {
    run.after(Step::Answered(answer.to_owned()), Spent::default())
        .is_ok_and(|next| {
            let rests = matches!(next.state(), State::Answered | State::WaitingForPerson(_));
            rests && next.unfinished().is_none()
        })
}

/// The step that takes `answer` to the agent of the run, once the item is claimed for its work again.
///
/// # Errors
/// The failure to claim it, also when the server refused: whatever is in the way can go. The run goes on
/// waiting.
async fn claimed_again(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    answer: String,
) -> Result<Step, Failure> {
    let session = begin_claim(connection, journal, record).await?;
    let claimed = claim(connection, record, session).await?;
    remember_claim(connection, record, claimed).await?;
    Ok(Step::Answered(answer))
}

/// Puts the agent's questions on the item, as a note, and holds the item for a person meanwhile,
/// so that it leaves everybody's ready list. The claim and the tree stay. An answer that is to be
/// approved stands on the item before its approval is asked: nobody approves what they cannot read.
/// The run is written down as told once all of it is there.
pub(super) async fn ask(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    questions: &Questions,
) -> Result<(), Failure> {
    if record.hold.is_some() {
        record.told = true;
        return Ok(());
    }
    if record.progress.run.asks_about_its_answer() {
        put_answer(connection, journal, record).await?;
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
    record.told = true;
    let key = record.progress.run.key();
    journal
        .write(record)
        .map_err(|error| unwritable(key, &error))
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

#[cfg(test)]
#[path = "questions/ending_tests.rs"]
mod tests;
