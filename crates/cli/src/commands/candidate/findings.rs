//! What follows from the check of a candidate, wherever it is told.

use yw_candidate::{ChangeName, Failure, Found, Outcome, StepEnd, StepRan, Trial, Verdict};

use super::record::Record;

impl Record {
    /// Whether trials are left that would tell more.
    pub(super) fn may_go_on(&self) -> bool {
        let verdict = self.verdict.as_ref();
        verdict.is_none_or(|verdict| verdict.is_open(&self.trials))
    }

    /// What can be left out to check the rest: each one of the changes that were found to break it, with all
    /// that cannot be joined without it. One that is there only because another one needs it is none of them.
    pub(super) fn removals(&self) -> Vec<Vec<&ChangeName>> {
        let Some(found) = self.found() else {
            return Vec::new();
        };
        let own = found.changes.iter();
        let own = own.filter(|change| !found.needed.contains(change));
        own.map(|change| self.candidate.with_dependents(change))
            .filter(|with| with.len() < self.candidate.changes.len())
            .collect()
    }

    /// Whether one of the changes that were found to break it names its work item.
    pub(super) fn has_items_to_tell(&self) -> bool {
        self.found().is_some_and(|found| {
            let mut changes = self.candidate.changes.iter();
            changes.any(|change| change.item.is_some() && found.changes.contains(&change.name))
        })
    }

    /// The command that the verdict names, where a reader has to tell whether two trials failed for the same
    /// reason: as it ended in the first trial in which it failed, and in the last one of just the changes that
    /// were found.
    pub(super) fn shown_failures(&self) -> Vec<(&Trial, &StepRan)> {
        let (failure, last_of): (_, Option<&[ChangeName]>) = match &self.verdict {
            Some(Verdict::Broken { failure, found, .. }) => (failure, Some(&found.changes)),
            Some(Verdict::BaseFails { failure }) => (failure, Some(&[])),
            Some(Verdict::Unsteady { failure, .. }) => (failure, None),
            Some(Verdict::Passed | Verdict::NoAnswer { .. }) | None => return Vec::new(),
        };
        let Failure::Step { step, .. } = failure else {
            return Vec::new();
        };
        let failed = |trial| {
            let ran = failing(trial).find(|ran| ran.step == *step)?;
            Some((trial, ran))
        };
        let first = self.trials.iter().find_map(failed);
        let last = last_of.and_then(|changes| {
            let mut trials = self.trials.iter().rev();
            trials.find_map(|trial| failed(trial).filter(|_| trial.changes == changes))
        });
        let last =
            last.filter(|(last, _)| first.is_none_or(|(first, _)| first.number != last.number));
        first.into_iter().chain(last).collect()
    }

    fn found(&self) -> Option<&Found> {
        match &self.verdict {
            Some(Verdict::Broken { found, .. }) => Some(found),
            Some(
                Verdict::Passed
                | Verdict::NoAnswer { .. }
                | Verdict::Unsteady { .. }
                | Verdict::BaseFails { .. },
            )
            | None => None,
        }
    }
}

/// The commands of `trial` that did not pass.
pub(super) fn failing(trial: &Trial) -> impl Iterator<Item = &StepRan> {
    let steps = match &trial.outcome {
        Outcome::Ran { steps, .. } => steps.as_slice(),
        Outcome::Joined { .. } | Outcome::Conflict { .. } | Outcome::NoAnswer { .. } => &[],
    };
    steps.iter().filter(|step| step.end != StepEnd::Passed)
}
