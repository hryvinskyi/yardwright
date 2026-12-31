//! What came of checking a candidate, as a person and a program are told of it.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use time::OffsetDateTime;

use yw_candidate::{
    ChangeName, Failure, Found, Purpose, Revision, StepRan, Stopped, Tree, Trial, Verdict,
};
use yw_domain::run::story::plain_line;

use super::findings::failing;
use super::journal::Journal;
use super::printed::end_of;
use super::record::{Machine, Record};
use super::reproducing::reproduced;
use super::shown::ShownCandidate;
use super::words;
use crate::shell_words::quoted;

/// How many lines of what a failing command printed are shown.
const LAST_LINES: usize = 5;

/// How many bytes of its output they are looked for in.
const LAST_BYTES: u64 = 8 * 1024;

/// The whole report of one candidate.
#[derive(Serialize)]
pub(super) struct Report<'a> {
    candidate: &'a ShownCandidate,
    verdict: Option<&'a Verdict>,
    /// Whether no change that was found can be left out; none where none was looked for.
    is_minimal: Option<bool>,
    commit: Option<&'a Revision>,
    /// The directory in which the outputs of the trials are.
    outputs: PathBuf,
    trials: &'a [Trial],
    /// The commands of which the end of what they printed is shown, each with its trial.
    #[serde(skip)]
    shown: Vec<(&'a Trial, &'a StepRan)>,
    reproduce: Vec<String>,
    next: Next,
    machine: &'a Machine,
    #[serde(with = "time::serde::rfc3339")]
    began_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    tried_at: Option<OffsetDateTime>,
}

/// The commands that lead on from here.
#[derive(Default, Serialize)]
struct Next {
    /// Goes on with what was not tried yet.
    #[serde(rename = "continue")]
    go_on: Option<String>,
    /// Tries everything once more.
    again: Option<String>,
    /// Each checks what is left without one of the changes that were found.
    without: Vec<String>,
    /// Writes on their work items what the changes that were found do.
    tell: Option<String>,
}

impl<'a> Report<'a> {
    /// Of what `record` holds, whose outputs are in `journal`.
    pub(super) fn of(record: &'a Record, journal: &Journal) -> Self {
        Self {
            candidate: &record.candidate,
            verdict: record.verdict.as_ref(),
            is_minimal: match &record.verdict {
                Some(Verdict::Broken { found, .. }) => Some(found.is_minimal()),
                Some(
                    Verdict::Passed
                    | Verdict::NoAnswer { .. }
                    | Verdict::Unsteady { .. }
                    | Verdict::BaseFails { .. },
                )
                | None => None,
            },
            commit: record.whole(),
            outputs: journal.outputs(&record.outputs),
            trials: &record.trials,
            shown: record.shown_failures(),
            reproduce: reproduced(record),
            next: next(record),
            machine: &record.machine,
            began_at: record.began_at,
            tried_at: record.tried_at,
        }
    }

    /// The report as lines for a person.
    pub(super) fn text(&self) -> String {
        let mut text = self.candidate.text();
        let machine = self.machine;
        let _ = write!(
            text,
            "\nTried on {} ({}, {}). What the commands printed is in {}",
            machine.name,
            machine.system,
            machine.git,
            self.outputs.display()
        );
        for trial in self.trials {
            self.trial(&mut text, trial);
        }
        self.printed(&mut text);
        text.push('\n');
        self.verdict(&mut text);
        if !self.reproduce.is_empty() {
            text.push_str("\nTo see it by hand, at the top of a checkout:");
            for line in &self.reproduce {
                let _ = write!(text, "\n  {line}");
            }
        }
        if !self.next.without.is_empty() {
            text.push_str(
                "\nNothing is known of the rest until it is checked. Without one of the changes:",
            );
            for line in &self.next.without {
                let _ = write!(text, "\n  {line}");
            }
        }
        if let Some(line) = &self.next.go_on {
            let _ = write!(text, "\nTo go on from here:\n  {line}");
        }
        if let Some(line) = &self.next.again {
            let _ = write!(text, "\nTo try everything once more:\n  {line}");
        }
        if let Some(line) = &self.next.tell {
            let _ = write!(text, "\nTo write this on their work items:\n  {line}");
        }
        text
    }

    fn trial(&self, text: &mut String, trial: &Trial) {
        let what = words::joined(trial.changes.iter(), self.candidate.changes.len());
        let again = match trial.purpose {
            Purpose::WholeAgain | Purpose::FoundAgain => " once more",
            Purpose::Whole | Purpose::Base | Purpose::Narrowing => "",
        };
        let place = match trial.tree {
            Tree::Clean => "",
            Tree::Used => " (in a used tree)",
        };
        let how = words::outcome(&trial.outcome);
        let _ = write!(text, "\n{}. {what}{again}{place}: {how}", trial.number);
        let outputs = failing(trial).filter_map(|step| step.output.as_deref());
        let outputs: Vec<&str> = outputs.collect();
        if !outputs.is_empty() {
            let _ = write!(text, ", see {}", outputs.join(", "));
        }
    }

    /// The end of what the failing command printed, where a reader has to tell whether two trials failed for
    /// the same reason.
    fn printed(&self, text: &mut String) {
        for (trial, ran) in &self.shown {
            let Some(output) = &ran.output else {
                continue;
            };
            let lines = last_lines(&self.outputs.join(output)).unwrap_or_default();
            if !lines.is_empty() {
                let _ = write!(
                    text,
                    "\nThe end of what '{}' printed in trial {}:",
                    ran.step, trial.number
                );
            }
            for line in lines {
                let _ = write!(text, "\n   | {line}");
            }
        }
    }

    fn verdict(&self, text: &mut String) {
        let Some(verdict) = self.verdict else {
            text.push_str("No result: the check goes on, or it was broken off.");
            return;
        };
        match verdict {
            Verdict::Passed => {
                text.push_str("Passed: the changes join, and every check passes on the result");
                if let Some(commit) = self.commit {
                    let _ = write!(text, ", {commit}");
                }
                text.push('.');
            }
            Verdict::NoAnswer { why } => {
                let _ = write!(
                    text,
                    "No answer: {}.\nThis says nothing against the changes.",
                    plain_line(why)
                );
            }
            Verdict::Unsteady { failure, changes } => {
                let _ = write!(
                    text,
                    "Not steady: {} with {}, and then it did not, on the same commits. So nothing \
                     that was checked can be trusted.",
                    alone(failure),
                    words::listed(changes)
                );
            }
            Verdict::BaseFails { failure } => {
                let _ = write!(
                    text,
                    "The base fails: {} without any of the changes, so this says nothing of them.",
                    alone(failure)
                );
            }
            Verdict::Broken {
                failure,
                also_failed,
                found,
            } => self.broken(text, failure, also_failed, found),
        }
    }

    fn broken(&self, text: &mut String, failure: &Failure, also_failed: &[String], found: &Found) {
        let does = does(&words::listed(&found.changes), failure, found);
        if found.is_minimal() {
            let _ = write!(text, "{does}.");
            if let Some(told) = needed_for(found) {
                let _ = write!(text, " {told}");
            }
            text.push_str(" Other changes may cause the same failure too.");
        } else {
            let _ = write!(text, "{does}. Whether it takes all of them is not known:");
            for removal in &found.unproven {
                let told = removal.trial.map_or_else(
                    || "not tried".to_owned(),
                    |number| format!("trial {number} does not tell, {}", self.end_of(number)),
                );
                let without = words::listed(&removal.without);
                let _ = write!(text, "\n   without {without}: {told}");
            }
            if !found.comes_back {
                text.push_str("\n   the failure was not seen once more on just these changes");
            }
        }
        match found.stopped {
            Some(Stopped::Trials) => {
                text.push_str("\nIt was looked for no further: the trials were used up.");
            }
            Some(Stopped::Time) => {
                text.push_str("\nIt was looked for no further: the time was up.");
            }
            Some(Stopped::NoAnswers) => {
                text.push_str("\nIt was looked for no further: trials in a row had no answer.");
            }
            None => {}
        }
        let is_step = matches!(failure, Failure::Step { .. });
        // Of a change that does not join, the first sentence tells what it needs.
        if is_step && !found.needed.is_empty() {
            let needed = words::listed(&found.needed);
            let _ = write!(
                text,
                "\nAnother of them cannot be joined without {needed}, so it was not tried so."
            );
        }
        if !also_failed.is_empty() {
            let _ = write!(
                text,
                "\nFailed too, and its cause was not looked for: {}.",
                also_failed.join(", ")
            );
        }
        if is_step {
            text.push_str(
                "\nWhich command fails was compared, and not why. A command that is split into \
                 several with names of their own tells more.",
            );
        }
    }

    /// How the trial with this `number` ended.
    fn end_of(&self, number: u32) -> String {
        let trial = self.trials.iter().find(|trial| trial.number == number);
        trial.map_or_else(String::new, |trial| words::outcome(&trial.outcome))
    }
}

/// What happened, where nobody asks who caused it.
fn alone(failure: &Failure) -> String {
    match failure {
        Failure::Step {
            step,
            has_started: true,
        } => format!("'{step}' failed"),
        Failure::Step {
            step,
            has_started: false,
        } => format!("'{step}' could not be started"),
        Failure::Conflict { change } => format!("{change} did not join"),
    }
}

/// What the changes do that were `found` to cause `failure`, where `all` stands for all of them.
pub(super) fn does(all: &str, failure: &Failure, found: &Found) -> String {
    let is_one = found.changes.len() == 1;
    match failure {
        Failure::Step { step, has_started } => {
            let (does, how) = if is_one {
                ("makes", "by itself")
            } else {
                ("make", "together")
            };
            if *has_started {
                format!("{all} {does} '{step}' fail {how}")
            } else {
                format!("{all} {does} it impossible to start '{step}'")
            }
        }
        Failure::Conflict { .. } => {
            let own = own_of(found);
            let does = if own.len() == 1 {
                "does not join the base"
            } else {
                "do not join each other"
            };
            if found.needed.is_empty() {
                return format!("{all} {does}");
            }
            let who = if own.len() == 1 { "it" } else { "one of them" };
            let own = words::listed(own);
            let needed = words::listed(&found.needed);
            format!("{own} {does} with {needed}, which {who} needs")
        }
    }
}

/// What is said of leaving out one of the changes that were `found`, where the failure was gone each time
/// that was tried; none of a single change.
pub(super) fn needed_for(found: &Found) -> Option<String> {
    if found.changes.len() == 1 {
        return None;
    }
    if found.needed.is_empty() {
        let told = "None of them can be left out of that: without it the failure is gone.";
        return Some(told.to_owned());
    }
    let own = own_of(found);
    let one_of = if own.len() == 1 { "" } else { "any one of " };
    let own = words::listed(own);
    Some(format!("Without {one_of}{own} the failure is gone."))
}

/// Those of the changes that were `found` that are not there only because another one needs them.
fn own_of(found: &Found) -> Vec<&ChangeName> {
    let all = found.changes.iter();
    all.filter(|change| !found.needed.contains(change))
        .collect()
}

/// The last lines of what is in `file`.
fn last_lines(file: &Path) -> io::Result<Vec<String>> {
    let (end, _) = end_of(file, LAST_BYTES)?;
    let lines = end.lines().map(plain_line).filter(|line| !line.is_empty());
    let mut lines: Vec<String> = lines.collect();
    Ok(lines.split_off(lines.len().saturating_sub(LAST_LINES)))
}

/// What there is to do after what `record` tells.
fn next(record: &Record) -> Next {
    let is_unsteady = matches!(record.verdict, Some(Verdict::Unsteady { .. }));
    let without = record.removals().into_iter();
    let id = record.candidate.id.short();
    Next {
        go_on: record.may_go_on().then(|| command(record, &[], true)),
        again: is_unsteady.then(|| command(record, &[], false)),
        without: without.map(|with| command(record, &with, false)).collect(),
        tell: record
            .has_items_to_tell()
            .then(|| format!("yw candidate tell {id}")),
    }
}

/// The command that checks the same candidate once more, `without` some of its changes.
fn command(record: &Record, without: &[&ChangeName], goes_on: bool) -> String {
    let candidate = &record.candidate;
    let mut line = format!("yw candidate check {}", quoted(&candidate.name));
    for change in &record.named {
        let _ = write!(line, " --change {}", quoted(change.as_str()));
    }
    let left_out = candidate.left_out.iter().map(|one| &one.name);
    for change in left_out.chain(without.iter().copied()) {
        let _ = write!(line, " --without {}", quoted(change.as_str()));
    }
    if goes_on {
        line.push_str(" --continue");
    }
    line
}
