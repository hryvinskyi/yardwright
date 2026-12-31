//! The host process's answers as a person reads them, and as `--json` prints them.
//!
//! Anything that took the socket's place can answer, so no text of an answer reaches the terminal as
//! it is: what a terminal would act on, or what turns the direction of a line round, is written out.

use std::fmt::Write as _;

use serde::Serialize;
use serde_json::Value;

use yw_secret::model::{
    ChainState, Delivery, Ended, JournalEntry, JournalEvent, JournaledUse, Output, RunEnd,
    SecretName, StreamEnd, shown,
};
use yw_secret::wire::{ErrorCode, Problem, RuleLine, RunAnswer, RunOutput, SummaryAnswer};

use crate::commands::slot::clock;
use crate::failure::sentence;

/// Where the person reads how the host process is installed, and what to do when it fails.
pub(super) const GUIDE: &str = "https://github.com/hryvinskyi/yardwright/blob/main/docs/secrets.md";

/// The status to exit with when a program's own does not fit, so that it is never taken for success.
const ANOTHER_STATUS: u8 = 255;

/// What came of a run, without the output: how the program ended, and where what it wrote is.
pub(super) fn outcome(ran: &RunAnswer) -> String {
    let mut text = match ran.ended {
        Ended::Status(status) => format!("The program ended with status {status}."),
        Ended::Signal(signal) => format!("The program was ended by signal {signal}."),
    };
    match &ran.output {
        RunOutput::Returned(output) => {
            for (stream, end) in [
                ("standard output", output.stdout.end),
                ("standard error", output.stderr.end),
            ] {
                text.push_str(&why_it_ended(stream, end));
            }
        }
        RunOutput::Private => {
            let _ = write!(
                text,
                " Its output is private. yw secret log --open {} shows it to the person in a window.",
                ran.run
            );
        }
        RunOutput::PrivateLost => {
            text.push_str(" Its output was to be kept for the person and is lost.");
        }
    }
    text
}

/// What is to be said of a stream that did not end by itself, after a space.
fn why_it_ended(stream: &str, end: StreamEnd) -> String {
    match end {
        StreamEnd::Whole => String::new(),
        StreamEnd::RoomRanOut => format!(" Its {stream} is cut: it wrote more than is kept."),
        StreamEnd::StillHeld => {
            format!(" A process it left behind still had its {stream} open when the run ended.")
        }
        StreamEnd::StillWritten => format!(
            " Its {stream} is cut: a process it left behind was still writing when the run ended."
        ),
    }
}

/// The status to exit with for a program that ended so: its own, or 128 and the number of the signal.
pub(super) fn status(ended: Ended) -> u8 {
    match ended {
        Ended::Status(status) => u8::try_from(status).ok(),
        Ended::Signal(signal) => u8::try_from(signal)
            .ok()
            .and_then(|signal| signal.checked_add(128)),
    }
    .unwrap_or(ANOTHER_STATUS)
}

/// What a rule covers and permits, each thing on a line of its own under the rule's key.
pub(super) fn rule(rule: &RuleLine) -> String {
    let mut lines = vec![format!("program: {}", shown(rule.program.as_str()))];
    let arguments = rule.arguments.iter();
    lines.extend(arguments.map(|argument| format!("argument: {}", shown(argument))));
    lines.push(
        if rule.more_may_follow {
            "more arguments: others may follow"
        } else {
            "more arguments: no others"
        }
        .to_owned(),
    );
    lines.push(format!("folder: {}", shown(rule.folder.as_str())));
    let bound = rule.bound.iter();
    lines.extend(bound.map(|file| format!("bound file: {}", shown(file.as_str()))));
    let mappings = rule.mappings.iter();
    lines.extend(mappings.map(|(variable, secret)| format!("secret: {secret} as {variable}")));
    lines.push(format!(
        "the program gets it: {}",
        match rule.permissions.delivery {
            Delivery::Descriptor => "through a descriptor",
            Delivery::Environment => "in the environment",
        }
    ));
    lines.push(format!(
        "output: {}",
        match rule.permissions.output {
            Output::Private => "stays private",
            Output::Returned => "comes back to the asker",
        }
    ));
    lines.push(format!("approved: {}", clock(rule.saved_at)));
    lines.push(match rule.for_task {
        Some(process) => format!("holds: until process {} ends", process.get()),
        None => "holds: until it is revoked or one of its secrets is set".to_owned(),
    });
    format!("{}\n  {}", rule.key, lines.join("\n  "))
}

/// An entry of the journal, on one line.
pub(super) fn entry(entry: &JournalEntry) -> String {
    let what = match &entry.event {
        JournalEvent::Asked(used)
        | JournalEvent::Starting(used)
        | JournalEvent::RuleSaved(used) => in_use(used),
        JournalEvent::Approved { used, scope } => format!("({}) {}", words(scope), in_use(used)),
        JournalEvent::Refused { used, why } => format!("({}) {}", words(why), in_use(used)),
        JournalEvent::Ended { used, how } => {
            let how = match how {
                RunEnd::Program(Ended::Status(status)) => format!("status {status}"),
                RunEnd::Program(Ended::Signal(signal)) => format!("signal {signal}"),
                RunEnd::NotStarted(why) => format!("not started: {}", words(why)),
            };
            format!("({how}) {}", in_use(used))
        }
        JournalEvent::RuleRevoked { key, secrets } => {
            format!("operation {key} secrets {}", names(secrets))
        }
        JournalEvent::SecretSet { secret } => secret.to_string(),
        JournalEvent::OutputOpened { run } => format!("run {run}"),
    };
    format!("{}  {} {what}", clock(entry.at), words(&entry.event.kind()))
}

fn in_use(used: &JournaledUse) -> String {
    let item = used.item.as_ref();
    let item = item.map(|item| format!(" item {}", shown(item.as_str())));
    format!(
        "run {} operation {} secrets {}{}",
        used.run,
        used.key,
        names(&used.secrets),
        item.unwrap_or_default()
    )
}

fn names<'a>(secrets: impl IntoIterator<Item = &'a SecretName>) -> String {
    let names: Vec<_> = secrets.into_iter().map(SecretName::as_str).collect();
    names.join(", ")
}

/// A word of the protocol as a person reads it.
fn words<T: Serialize>(word: &T) -> String {
    match serde_json::to_value(word) {
        Ok(Value::String(word)) => word.replace('_', " "),
        _ => String::new(),
    }
}

/// The counts and the operations of a work item, after the state of the journal they were read from.
/// The item itself is left out, as everything else that is text.
pub(super) fn summary(answer: &SummaryAnswer) -> String {
    let mut lines = vec![match answer.chain {
        ChainState::Holds => "journal: holds".to_owned(),
        ChainState::Torn { line } => format!("journal: torn at line {line}"),
        ChainState::Broken { line } => {
            format!("journal: broken at line {line}, and nothing from there on is counted")
        }
    }];
    let counts = answer.summary.counts.iter();
    lines.extend(counts.map(|(kind, count)| format!("{}: {count}", words(kind))));
    let keys = answer.summary.keys.iter();
    lines.extend(keys.map(|key| format!("operation: {key}")));
    lines.join("\n")
}

/// Why a request was not done, in the host process's words, and what to do about it on this command
/// line.
pub(super) fn problem(problem: &Problem) -> String {
    let said = sentence(&shown(&problem.message));
    match advice(problem.code) {
        Some(advice) => format!("{said} {advice}"),
        None => said,
    }
}

/// What the person can do, where the host process's own sentence leaves it open.
fn advice(code: ErrorCode) -> Option<String> {
    match code {
        ErrorCode::Busy => Some("Answer or close the open window, and ask again.".to_owned()),
        ErrorCode::UnknownSecret => {
            Some("yw secret set <name> opens the window in which it is set.".to_owned())
        }
        ErrorCode::UnknownRule => Some("yw secret rules list shows the rules.".to_owned()),
        ErrorCode::UnknownOutput => Some("yw secret log shows the runs.".to_owned()),
        ErrorCode::VaultLocked => Some("Unlock the keychain, and ask again.".to_owned()),
        ErrorCode::OtherProtocol => Some(format!(
            "Install the host process that came with this yw: {GUIDE} says how."
        )),
        ErrorCode::PersonUnavailable
        | ErrorCode::VaultLost
        | ErrorCode::VaultRefused
        | ErrorCode::VaultDamaged
        | ErrorCode::VaultUnavailable
        | ErrorCode::JournalUnavailable
        | ErrorCode::NotStarted
        | ErrorCode::Internal => Some(format!("{GUIDE} says what to do.")),
        ErrorCode::Refused
        | ErrorCode::TimedOut
        | ErrorCode::Withdrawn
        | ErrorCode::UnreadableOutput
        | ErrorCode::CannotBind
        | ErrorCode::Changed
        | ErrorCode::Malformed
        | ErrorCode::TooLong => None,
    }
}

#[cfg(test)]
mod tests;
