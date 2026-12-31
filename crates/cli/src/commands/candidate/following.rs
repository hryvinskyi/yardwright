//! What a person hears of the trials while they go on, and the writing down of each.

use std::io;
use std::mem;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use time::OffsetDateTime;

use yw_candidate::{Ahead, Attempt, Outcome, StepEnd, StepRan, Trial};
use yw_run_local::Follows;

use super::journal::Journal;
use super::record::Record;
use super::words;
use crate::commands::kept::clear;
use crate::output::{Printer, took};

/// Writes the trials of one check down and tells of them.
pub(super) struct Keeping<'a> {
    /// Where they are written.
    pub(super) journal: &'a Journal,
    /// What is written there.
    pub(super) record: Record,
    /// What takes the place of that once a trial ended: the check that begins anew leaves what was known
    /// until it knows something itself.
    pub(super) fresh: Option<Record>,
    /// When all trials have to be over.
    pub(super) deadline: Instant,
    /// Where they are told.
    pub(super) printer: Printer,
}

impl Keeping<'_> {
    /// Writes down what is known.
    pub(super) fn write(&self) -> io::Result<()> {
        self.journal.write(&self.record)
    }

    /// Where what the commands print goes.
    pub(super) fn outputs(&self) -> PathBuf {
        let writing = self.fresh.as_ref().unwrap_or(&self.record);
        self.journal.outputs(&writing.outputs)
    }

    fn total(&self) -> usize {
        self.record.candidate.changes.len()
    }
}

impl Follows for Keeping<'_> {
    fn begins(&mut self, attempt: &Attempt<'_>) {
        let names = attempt.changes.iter().map(|change| &change.name);
        let what = words::joined(names, self.total());
        self.printer
            .note(&format!("trial {}: {what}", attempt.number));
    }

    fn ran(&mut self, step: &StepRan) {
        let printed = step.output.as_ref().filter(|_| step.end != StepEnd::Passed);
        let place = printed.map_or_else(String::new, |file| format!(", see {file}"));
        self.printer
            .note(&format!("  {}{place}", words::step(step)));
    }

    fn narrows(&mut self, ahead: &Ahead) {
        let last = self.record.trials.iter().rev().find_map(taken);
        let last = last.map_or_else(String::new, |time| {
            format!(" The last one took {}.", took(time))
        });
        let left = self.deadline.saturating_duration_since(Instant::now());
        self.printer.note(&format!(
            "looking for the changes that cause it. One takes up to {} more trials, two take up to {}. \
             {} may be made, in {}.{last}",
            ahead.for_one,
            ahead.for_two,
            ahead.left,
            took(left),
        ));
    }

    fn keep(&mut self, trial: &Trial) -> io::Result<()> {
        match &trial.outcome {
            Outcome::Joined { .. } | Outcome::Conflict { .. } | Outcome::NoAnswer { .. } => {
                let how = words::outcome(&trial.outcome);
                self.printer.note(&format!("  {how}"));
            }
            // Each of its commands was told when it ended.
            Outcome::Ran { .. } => {}
        }
        let before = self.fresh.take().map(|fresh| {
            let before = mem::replace(&mut self.record, fresh);
            before.outputs
        });
        self.record.add(trial.clone(), OffsetDateTime::now_utc());
        self.write()?;
        if let Some(before) = before
            && let Err(error) = clear(&self.journal.outputs(&before))
        {
            tracing::debug!(%error, "what earlier trials printed could not be deleted");
        }
        Ok(())
    }
}

/// How long the commands of `trial` ran; none when none did.
fn taken(trial: &Trial) -> Option<Duration> {
    match &trial.outcome {
        Outcome::Ran { steps, .. } => Some(Duration::from_millis(
            steps.iter().map(|step| step.took_ms).sum(),
        )),
        Outcome::Joined { .. } | Outcome::Conflict { .. } | Outcome::NoAnswer { .. } => None,
    }
}
