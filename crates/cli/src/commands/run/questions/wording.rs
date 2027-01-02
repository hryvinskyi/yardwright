//! What the terminal says to a person whose run waits for them.

use yw_domain::run::pipeline::StepOutcome;
use yw_domain::run::step::StepText;
use yw_run::{Run, State};

use super::super::super::journal::record::Record;

/// What the terminal says of a run that waits for its person: what it asks and the commands that answer
/// it, once that is on the item, and how it gets there before. None for a run that asks nothing or has its answer.
pub(in crate::commands::run) fn what_is_asked(record: &Record) -> Option<String> {
    let run = &record.progress.run;
    let State::WaitingForAnswer(questions) = run.state() else {
        return None;
    };
    if record.saved_answer().is_some() {
        return None;
    }
    if !record.told {
        let missing = record.unnoted_answer().map_or("question", |_| "answer");
        return Some(format!(
            "The server has not confirmed that the {missing} is on the item, so nothing is asked of you yet. yw run resume {} puts it there and asks you.\n",
            run.key()
        ));
    }
    let asked = run.asks_about_its_answer().then_some(record);
    let beside = asked.and_then(said_beside).unwrap_or_default();
    let outcome = asked.and_then(outcome_line).unwrap_or_default();
    Some(format!(
        "{outcome}{beside}{questions}{}\n",
        how_to_answer(run)
    ))
}

/// The line that says what the last answer comes to, which settles the steps after it; none when it comes
/// to nothing of the kind.
fn outcome_line(record: &Record) -> Option<String> {
    let answer = record.progress.run.step_answers().last()?;
    let outcome = answer.outcome.as_ref()?;
    Some(format!(
        "The answer of step `{}` comes to `{outcome}`.\n",
        answer.step
    ))
}

/// What is said of a run that came to its end: what its answer comes to where that is all it came to, and
/// what its agent told its person alone.
pub(in crate::commands::run) fn said_at_the_end(record: &Record) -> Option<String> {
    let answered = record.progress.run.comes_to_an_answer().then_some(record);
    let said = [answered.and_then(outcome_line), said_beside(record)];
    let said: String = said.into_iter().flatten().collect();
    (!said.is_empty()).then_some(said)
}

/// The line that says what the agent told its person alone beside its answer; none when it told them
/// nothing.
fn said_beside(record: &Record) -> Option<String> {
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
    let outcomes = run.outcomes_to_decide();
    if !outcomes.is_empty() {
        let outcomes: Vec<&str> = outcomes.iter().map(StepOutcome::as_str).collect();
        return format!(
            "Decide with yw run answer {key} <word>, with one of these words: {}; or say what to change in the answer with yw run answer {key} \"<your changes>\", or stop the run with yw run stop {key}.",
            outcomes.join(", ")
        );
    }
    format!(
        "Answer with yw run answer {key} \"<your answer>\", or stop the run with yw run stop {key}."
    )
}

#[cfg(test)]
#[path = "wording_tests.rs"]
mod tests;
