//! What the agent of a run asks its person: put on the item, answered here, and taken off it again.

use std::sync::atomic::Ordering;

use yw_client::api::{HoldRecorded, ReasonRequest, RunNoteKind};
use yw_domain::item::NoteText;
use yw_domain::run::step::StepText;
use yw_run::{Questions, Run, RunKey, Spent, State, Step};

use super::super::agents::programs;
use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::answer_note::put_answer;
use super::caller::Caller;
use super::claims::{begin_claim, claim, remember_claim};
use super::crew::Crew;
use super::destination::checked_work_forge;
use super::drive::drive;
use super::layout::{checkout_of, run_trees};
use super::policy::{
    check_recorded_worktree, is_reviewed, pin_policy, require_recorded_worktree, saved_settings,
};
use super::refusals::unwritable;
use super::saved::{checkpoint, lock_run, principal, read};
use super::stepping::{broken, limit_reached, settle};
use super::stop::stop_on_signals;
use super::tree::confirm_slot;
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
    // Consent to the last answer ends the run: no agent works on, so nothing an agent needs is asked for.
    let ends = is_the_end(&record.progress.run, &answer);
    let reached = if ends {
        None
    } else {
        record.progress.run.limit_before_agent()
    };
    let programs = (!ends && reached.is_none())
        .then(|| programs(&settings, is_reviewed(&record), ctx))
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
        return drive(connection, journal, record, &settings, None, ctx, caller).await;
    }
    if !ends {
        let trees = run_trees(&record);
        checked_work_forge(&trees, &settings, &record)?;
        confirm_slot(connection, ctx, &record).await?;
    }
    if record.progress.run.waits_for_approval() {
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
    lift_question(connection, journal, &mut record, "was answered").await?;
    let step = if ends {
        Step::Answered(answer)
    } else {
        claimed_again(connection, journal, &mut record, answer).await?
    };
    record.remote_answer = None;
    record.progress.run = settle(&record.progress.run, step);
    record.told = false;
    checkpoint(journal, &record)?;
    drive(connection, journal, record, &settings, crew, ctx, caller).await
}

/// Whether `run` is over with `answer`, as its person's consent to the last thing it said is.
pub(super) fn is_the_end(run: &Run, answer: &str) -> bool {
    run.after(Step::Answered(answer.to_owned()), Spent::default())
        .is_ok_and(|next| *next.state() == State::Answered)
}

/// The step that takes `answer` to the agent of the run, once the item is claimed for its work again.
///
/// # Errors
/// The failure of a server that gave no decision. The run goes on waiting, so the same answer can be
/// given again once the server is back, and a watcher gives the one it saved.
async fn claimed_again(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    answer: String,
) -> Result<Step, Failure> {
    let session = begin_claim(connection, journal, record).await?;
    match claim(connection, record, session).await {
        Ok(claimed) => {
            remember_claim(connection, record, claimed).await?;
            Ok(Step::Answered(answer))
        }
        Err(failure) if failure.kind == Kind::Unreachable => Err(failure),
        Err(failure) => {
            tracing::debug!(code = failure.code, "the item could not be claimed again");
            Ok(broken("the item could not be claimed again".to_owned()))
        }
    }
}

/// What the terminal says of a run that waits for its person: what it asks and the commands that answer
/// it, once that is on the item, and how it gets there before. None for a run that asks nothing.
pub(super) fn what_is_asked(record: &Record) -> Option<String> {
    let run = &record.progress.run;
    let State::WaitingForAnswer(questions) = run.state() else {
        return None;
    };
    if !record.told {
        let missing = record.unnoted_answer().map_or("question", |_| "answer");
        return Some(format!(
            "The server has not confirmed that the {missing} is on the item, so nothing is asked of you yet. yw run resume {} puts it there and asks you.\n",
            run.key()
        ));
    }
    let approval = run.waits_for_approval().then_some(record);
    let beside = approval.and_then(said_beside).unwrap_or_default();
    Some(format!("{beside}{questions}{}\n", how_to_answer(run)))
}

/// The line that says what the agent told its person alone beside its answer; none when it told them
/// nothing.
pub(super) fn said_beside(record: &Record) -> Option<String> {
    let reply = StepText::said(&record.progress.reply)?;
    Some(format!("Its agent answered: {}\n", reply.start()))
}

/// The commands that answer what `run` asks.
fn how_to_answer(run: &Run) -> String {
    let key = run.key();
    if run.waits_for_approval() {
        return format!(
            "Approve it with yw run answer {key} Approve, or say what to change with yw run answer {key} \"<your changes>\", or stop the run with yw run stop {key}."
        );
    }
    format!(
        "Answer with yw run answer {key} \"<your answer>\", or stop the run with yw run stop {key}."
    )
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
    if record.progress.run.waits_for_approval() {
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
#[path = "questions_tests.rs"]
mod tests;
