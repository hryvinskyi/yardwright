//! What was tried of a candidate, and what that shows. A change is named by its place among those of the
//! report, from 0.

use serde::{Deserialize, Serialize};

use super::lists::{FirstOf, Picked, ShortLine};
use super::want::ChangePlaces;
use crate::run::bounded::at_most;
use crate::run::foreign_line::ForeignLine;

/// The most changes that are named at once: all that a candidate has.
const MOST_PLACES: usize = Picked::<u16>::MAX;

/// Some changes that were joined and checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedTrial {
    /// Its number, which no other trial of the candidate has.
    pub number: u32,
    /// What it was made for.
    pub purpose: TrialPurpose,
    /// The changes; none for the base as it is.
    #[serde(deserialize_with = "at_most::<MOST_PLACES, _, _>")]
    pub changes: Vec<u16>,
    /// Whether its commands could find what those of an earlier trial built or fetched.
    pub in_used_tree: bool,
    /// How many seconds its commands took together.
    pub seconds: u32,
    /// How it ended.
    pub outcome: TrialOutcome,
}

/// What a trial is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialPurpose {
    /// To learn whether the candidate holds.
    Whole,
    /// To learn whether a failure of the whole comes back.
    WholeAgain,
    /// To learn whether the base fails by itself.
    Base,
    /// To find the changes that break a check together.
    Narrowing,
    /// To learn whether the failure of the changes that were found comes back.
    FoundAgain,
}

/// How a trial ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrialOutcome {
    /// The changes join, and no command has anything against the result.
    Passed,
    /// The changes join, and no command was to run.
    Joined,
    /// A command failed.
    Failed {
        /// The first that did.
        step: ShortLine,
        /// In which way.
        how: ShortLine,
        /// How many others did not pass.
        others: u32,
    },
    /// A command could not be started.
    NotStarted {
        /// The first that could not.
        step: ShortLine,
        /// How many others did not pass.
        others: u32,
    },
    /// A change does not join those before it.
    Conflict {
        /// The change.
        change: u16,
        /// The files on which they disagree.
        files: FirstOf<ShortLine, 5>,
    },
    /// What the trial needs was not there.
    NoAnswer {
        /// What was not there.
        why: ShortLine,
    },
}

/// The failure whose cause is looked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReportedFailure {
    /// A command fails.
    Step {
        /// The command.
        step: ShortLine,
        /// Whether it failed after it started, rather than not to start at all.
        has_started: bool,
    },
    /// A change does not join those before it.
    Conflict {
        /// The change.
        change: u16,
    },
}

/// Whether a candidate holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReportedVerdict {
    /// All its changes join, and every check passes on the result.
    Passed,
    /// Nothing is known of it.
    NoAnswer {
        /// What was not there.
        why: ForeignLine,
    },
    /// A failure was there, and then not, on the same commits.
    Unsteady {
        /// The failure.
        failure: ReportedFailure,
        /// The changes.
        #[serde(deserialize_with = "at_most::<MOST_PLACES, _, _>")]
        changes: Vec<u16>,
    },
    /// The base fails without any of the changes.
    BaseFails {
        /// The failure.
        failure: ReportedFailure,
    },
    /// Its changes break it.
    Broken(Box<BrokenBy>),
}

/// What breaks a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrokenBy {
    /// The first failure, whose cause was looked for.
    pub failure: ReportedFailure,
    /// The commands that failed as well, and whose cause was not.
    pub also_failed: FirstOf<ShortLine, 20>,
    /// The changes that show the failure together.
    #[serde(deserialize_with = "at_most::<MOST_PLACES, _, _>")]
    pub changes: Vec<u16>,
    /// Those of them that another one cannot be joined without, so that it was not tried so.
    #[serde(deserialize_with = "at_most::<MOST_PLACES, _, _>")]
    pub needed: Vec<u16>,
    /// Whether the failure was seen twice on just these changes.
    pub comes_back: bool,
    /// What was not shown to be needed for the failure.
    pub unproven: FirstOf<Unproven, 20>,
    /// What can be left out to check the rest: each one of the changes, with all that cannot be joined without
    /// it.
    pub without: FirstOf<ChangePlaces, 20>,
    /// Why it was looked for no further; `None` when the search came to its end.
    pub stopped: Option<SearchEnd>,
}

impl BrokenBy {
    /// Whether the failure is there with these changes and with no fewer of them.
    pub fn is_minimal(&self) -> bool {
        self.comes_back && self.unproven.first().is_empty()
    }
}

/// Changes without which the failure may still be there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unproven {
    /// The changes: one, with all that cannot be joined without it.
    pub without: ChangePlaces,
    /// The trial that did not tell; `None` when it was not made.
    pub trial: Option<u32>,
}

/// Why no more was tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchEnd {
    /// As many trials were made as may be.
    Trials,
    /// The time was up.
    Time,
    /// Trials in a row had no answer.
    NoAnswers,
}

impl TrialOutcome {
    pub(super) const fn place(&self) -> Option<u16> {
        match self {
            Self::Conflict { change, .. } => Some(*change),
            Self::Passed
            | Self::Joined
            | Self::Failed { .. }
            | Self::NotStarted { .. }
            | Self::NoAnswer { .. } => None,
        }
    }
}

impl ReportedFailure {
    const fn place(&self) -> Option<u16> {
        match self {
            Self::Conflict { change } => Some(*change),
            Self::Step { .. } => None,
        }
    }
}

impl ReportedVerdict {
    /// The place of every change that it names.
    pub(super) fn places(&self) -> Vec<u16> {
        match self {
            Self::Passed | Self::NoAnswer { .. } => Vec::new(),
            Self::BaseFails { failure } => failure.place().into_iter().collect(),
            Self::Unsteady { failure, changes } => failure
                .place()
                .into_iter()
                .chain(changes.iter().copied())
                .collect(),
            Self::Broken(broken) => {
                let unproven = broken.unproven.first().iter().map(|one| &one.without);
                let picked = unproven.chain(broken.without.first());
                let listed = broken.changes.iter().chain(&broken.needed);
                let listed = listed.chain(picked.flat_map(|one| one.all())).copied();
                broken.failure.place().into_iter().chain(listed).collect()
            }
        }
    }
}
