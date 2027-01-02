//! What is written down of a candidate that is checked.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_candidate::{ChangeName, Outcome, Revision, Step, Trial, Verdict};

use super::shown::ShownCandidate;

/// The shape in which this yw writes a record.
pub(super) const VERSION: u32 = 1;

/// The check of a candidate: what was tried on which machine, and what came of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Record {
    /// The shape that it is written in.
    pub(super) version: u32,
    /// What was checked.
    pub(super) candidate: ShownCandidate,
    /// The changes that the person named in place of the project's list.
    pub(super) named: Vec<ChangeName>,
    /// The commands that make a tree ready.
    pub(super) prepare: Vec<Step>,
    /// The commands that judge it.
    pub(super) checks: Vec<Step>,
    /// Where it was checked.
    pub(super) machine: Machine,
    /// The directory, among those of this candidate, of what the commands printed.
    pub(super) outputs: String,
    /// Where the tree of the trials is, from before it is made until it is gone.
    pub(super) tree: Option<PathBuf>,
    /// The process that checks it, for as long as it does. One that was killed stays named.
    #[serde(default)]
    pub(super) checked_by: Option<i32>,
    /// When a check from the start began of which no trial ended yet: what stands below is of the one before.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub(super) anew_since: Option<OffsetDateTime>,
    /// When the first trial began.
    #[serde(with = "time::serde::rfc3339")]
    pub(super) began_at: OffsetDateTime,
    /// When the last trial ended.
    #[serde(with = "time::serde::rfc3339::option")]
    pub(super) tried_at: Option<OffsetDateTime>,
    /// The trials that ended.
    pub(super) trials: Vec<Trial>,
    /// Whether it holds; none until that is known.
    pub(super) verdict: Option<Verdict>,
}

/// What a result may depend on that is no part of a candidate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Machine {
    /// What it is called.
    pub(super) name: String,
    /// Its system and the kind of its processor.
    pub(super) system: String,
    /// What its Git says of its version.
    pub(super) git: String,
}

impl Record {
    /// What is known of the check that is at work on it.
    pub(super) fn of_the_check_at_work(self) -> Self {
        match self.anew_since {
            Some(began_at) => Self {
                began_at,
                tried_at: None,
                trials: Vec::new(),
                verdict: None,
                ..self
            },
            None => self,
        }
    }

    /// What is known of the check from the start that began at `began_at`: nothing for as long as all that
    /// stands here is of one before.
    pub(super) fn of_the_check_begun_at(mut self, began_at: OffsetDateTime) -> Self {
        if self.anew_since.unwrap_or(self.began_at) < began_at {
            self.anew_since = Some(began_at);
        }
        self.of_the_check_at_work()
    }

    /// Says that no check is at work on it. What a check from the start leaves without a result is what was
    /// known before.
    pub(super) fn is_let_go(&mut self) {
        self.checked_by = None;
        self.anew_since = None;
    }

    /// Adds `trial`, in place of one with its number.
    pub(super) fn add(&mut self, trial: Trial, at: OffsetDateTime) {
        self.trials.retain(|other| other.number != trial.number);
        self.trials.push(trial);
        self.tried_at = Some(at);
    }

    /// The commit that just `changes` make together; none when no trial joined them.
    fn made_of<'a>(
        &'a self,
        changes: impl Iterator<Item = &'a ChangeName> + Clone,
    ) -> Option<&'a Revision> {
        let trials = self.trials.iter().rev();
        let mut trials = trials.filter(|trial| trial.changes.iter().eq(changes.clone()));
        trials.find_map(commit_of)
    }

    /// The commit that all the changes make together, once they were joined.
    pub(super) fn whole(&self) -> Option<&Revision> {
        let changes = self.candidate.changes.iter().map(|change| &change.name);
        self.made_of(changes)
    }

    /// The commit of the changes that were found to break it.
    pub(super) fn minimal(&self) -> Option<&Revision> {
        let Some(Verdict::Broken { found, .. }) = &self.verdict else {
            return None;
        };
        self.made_of(found.changes.iter())
    }
}

fn commit_of(trial: &Trial) -> Option<&Revision> {
    match &trial.outcome {
        Outcome::Ran { commit, .. } | Outcome::Joined { commit } => Some(commit),
        Outcome::Conflict { .. } | Outcome::NoAnswer { .. } => None,
    }
}
