//! How trials, failures and changes are put into words.

use std::time::Duration;

use yw_candidate::{ChangeName, Outcome, StepEnd, StepRan};
use yw_domain::run::story::plain_line;
use yw_domain::settings::format_duration;

/// How many changes are named one by one where they are all there are.
const NAMED: usize = 5;

/// `names` in one line.
pub(super) fn listed<'a>(names: impl IntoIterator<Item = &'a ChangeName>) -> String {
    let names: Vec<&str> = names.into_iter().map(ChangeName::as_str).collect();
    names.join(", ")
}

/// What was joined in a trial of a candidate of `total` changes.
pub(super) fn joined<'a>(
    names: impl ExactSizeIterator<Item = &'a ChangeName>,
    total: usize,
) -> String {
    match names.len() {
        0 => "the base alone".to_owned(),
        count if count == total && total > NAMED => format!("all {total} changes"),
        _ => listed(names),
    }
}

/// How a command ended, with its name and its time.
pub(super) fn step(ran: &StepRan) -> String {
    let end = match &ran.end {
        StepEnd::Passed => "passed".to_owned(),
        StepEnd::NotStarted => "could not be started".to_owned(),
        StepEnd::Failed { how } => format!("failed: {how}"),
    };
    let time = took(Duration::from_millis(ran.took_ms));
    format!("{} {end} ({time})", ran.step)
}

/// How a trial ended.
pub(super) fn outcome(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Ran { steps, .. } => {
            let steps: Vec<String> = steps.iter().map(step).collect();
            steps.join("; ")
        }
        Outcome::Joined { .. } => "joined".to_owned(),
        Outcome::Conflict { change, files } => {
            let files: Vec<String> = files.iter().map(|file| plain_line(file)).collect();
            format!(
                "{change} does not join those before it: they disagree on {}",
                files.join(", ")
            )
        }
        Outcome::NoAnswer { why } => format!("no answer: {}", plain_line(why)),
    }
}

/// How long something took, in whole seconds.
pub(super) fn took(time: Duration) -> String {
    if time < Duration::from_secs(1) {
        return "under 1s".to_owned();
    }
    time.try_into()
        .map(format_duration)
        .unwrap_or_else(|_| "longer than can be said".to_owned())
}
