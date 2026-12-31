//! A trial: some changes of a candidate joined and checked, and what that says of a failure.

use serde::{Deserialize, Serialize};

use crate::change::{ChangeName, Revision};
use crate::composition::Joined;

/// What joins changes and runs the commands on the result.
pub trait Trials {
    /// Why no more can be tried at all: a person stopped it, or its records cannot be written.
    type Error;

    /// Joins the changes and runs the commands, or says which of them does not join.
    ///
    /// # Errors
    /// [`Self::Error`], after which nothing is asked any more.
    fn run(&mut self, attempt: &Attempt<'_>) -> Result<Outcome, Self::Error>;

    /// Joins the changes and runs nothing.
    ///
    /// # Errors
    /// [`Self::Error`], after which nothing is asked any more.
    fn join(&mut self, attempt: &Attempt<'_>) -> Result<Outcome, Self::Error>;

    /// Keeps a trial that ended, so that it outlives whatever ends the rest.
    ///
    /// # Errors
    /// [`Self::Error`], after which nothing is asked any more.
    fn keep(&mut self, trial: &Trial) -> Result<(), Self::Error>;

    /// Whether the time for all of them is up.
    fn is_time_up(&self) -> bool;

    /// Told once, before the changes are narrowed down to those that break a check.
    fn narrows(&mut self, ahead: &Ahead);
}

/// What is to be tried.
#[derive(Debug)]
pub struct Attempt<'a> {
    /// The number of the trial, which no other of the candidate has.
    pub number: u32,
    /// The changes, in the order in which they are joined; none for the base as it is.
    pub changes: &'a [Joined],
    /// What the commands may find of the trials before.
    pub tree: Tree,
}

/// What the commands of a trial may find of those before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tree {
    /// Nothing.
    Clean,
    /// The files that belong to no commit on purpose, such as what was built or fetched.
    Used,
}

/// What a trial is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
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

impl Purpose {
    /// Whether it asks once more what is known already.
    const fn repeats(self) -> bool {
        match self {
            Self::WholeAgain | Self::FoundAgain => true,
            Self::Whole | Self::Base | Self::Narrowing => false,
        }
    }
}

/// A trial that ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trial {
    /// Its number, by which its records are found.
    pub number: u32,
    /// What it was made for.
    pub purpose: Purpose,
    /// The changes that were joined.
    pub changes: Vec<ChangeName>,
    /// What its commands may have found of the trials before.
    pub tree: Tree,
    /// How it ended.
    pub outcome: Outcome,
}

impl Trial {
    /// Whether it answers what a trial of `changes` for `purpose` would ask.
    pub(crate) fn answers(&self, changes: &[Joined], purpose: Purpose) -> bool {
        let is_asked = if purpose.repeats() {
            self.purpose == purpose
        } else {
            !self.purpose.repeats()
        };
        is_asked && self.changes.iter().eq(changes.iter().map(|one| &one.name))
    }
}

/// How a trial ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    /// The commands ran on what the changes made together: those that prepare up to the first that
    /// failed, and every check once none of them did.
    Ran {
        /// The commit that the changes made together.
        commit: Revision,
        /// The commands, in their order.
        steps: Vec<StepRan>,
    },
    /// The changes were joined, and no command was to run.
    Joined {
        /// The commit that they made together.
        commit: Revision,
    },
    /// A change does not join those before it.
    Conflict {
        /// The change.
        change: ChangeName,
        /// The files on which they disagree.
        files: Vec<String>,
    },
    /// Nothing is known: whatever the trial needs was not there.
    NoAnswer {
        /// What was not there, for a person to read.
        why: String,
    },
}

/// A command that ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRan {
    /// The name of the command.
    pub step: String,
    /// How it ended.
    pub end: StepEnd,
    /// How many milliseconds it took.
    pub took_ms: u64,
    /// The name of the file with what it printed.
    pub output: Option<String>,
}

/// How a command ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepEnd {
    /// It had nothing against the changes.
    Passed,
    /// The program that it names could not be started.
    NotStarted,
    /// It failed.
    Failed {
        /// In which way, for a person to read.
        how: String,
    },
}

/// The failure whose cause is looked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Failure {
    /// A command fails.
    Step {
        /// The name of the command.
        step: String,
        /// Whether it failed after it started, rather than not to start at all.
        has_started: bool,
    },
    /// A change does not join those before it.
    Conflict {
        /// The change.
        change: ChangeName,
    },
}

/// What a trial says of a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Judged {
    /// It is there.
    There,
    /// It is not.
    Gone,
    /// Nothing: the trial ended before it could show, or in another way.
    Unclear,
}

impl Failure {
    /// Whether a program that a command names could not be started.
    pub(crate) const fn is_a_missing_program(&self) -> bool {
        match self {
            Self::Step { has_started, .. } => !*has_started,
            Self::Conflict { .. } => false,
        }
    }

    /// Whether the command that fails was started in `outcome`, however it ended.
    pub(crate) fn is_started_in(&self, outcome: &Outcome) -> bool {
        let (Self::Step { step, .. }, Outcome::Ran { steps, .. }) = (self, outcome) else {
            return false;
        };
        let mut ran = steps.iter().filter(|ran| ran.step == *step);
        ran.any(|ran| ran.end != StepEnd::NotStarted)
    }

    /// The first failure of `outcome`.
    pub(crate) fn first_of(outcome: &Outcome) -> Option<Self> {
        match outcome {
            Outcome::Ran { steps, .. } => steps.iter().find_map(|ran| match ran.end {
                StepEnd::Passed => None,
                StepEnd::NotStarted => Some((ran, false)),
                StepEnd::Failed { .. } => Some((ran, true)),
            }),
            Outcome::Conflict { change, .. } => {
                return Some(Self::Conflict {
                    change: change.clone(),
                });
            }
            Outcome::Joined { .. } | Outcome::NoAnswer { .. } => None,
        }
        .map(|(ran, has_started)| Self::Step {
            step: ran.step.clone(),
            has_started,
        })
    }

    /// What `outcome` says of it.
    pub(crate) fn judge(&self, outcome: &Outcome) -> Judged {
        match (self, outcome) {
            (Self::Step { step, has_started }, Outcome::Ran { steps, .. }) => {
                let ran = steps.iter().find(|ran| ran.step == *step);
                match ran.map(|ran| &ran.end) {
                    Some(StepEnd::Passed) => Judged::Gone,
                    Some(StepEnd::NotStarted) if !has_started => Judged::There,
                    Some(StepEnd::Failed { .. }) if *has_started => Judged::There,
                    Some(StepEnd::NotStarted | StepEnd::Failed { .. }) | None => Judged::Unclear,
                }
            }
            (Self::Conflict { change }, Outcome::Conflict { change: other, .. }) => {
                if change == other {
                    Judged::There
                } else {
                    Judged::Unclear
                }
            }
            (Self::Conflict { .. }, Outcome::Ran { .. } | Outcome::Joined { .. }) => Judged::Gone,
            (Self::Step { .. }, Outcome::Conflict { .. } | Outcome::Joined { .. })
            | (_, Outcome::NoAnswer { .. }) => Judged::Unclear,
        }
    }
}

/// How much narrowing may take, said before it begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ahead {
    /// How many trials it takes at most when one change breaks the check by itself.
    pub for_one: u32,
    /// How many when two changes break it together.
    pub for_two: u32,
    /// How many may still be made.
    pub left: u32,
}

impl Ahead {
    /// Among `changes`, with `left` trials to make.
    pub(crate) fn among(changes: usize, left: u32) -> Self {
        let (one, two) = (halvings(changes), halvings(changes.saturating_sub(1)));
        // Each change that is found is tried without the rest, and at the end the failure has to come
        // back. Of two, one was tried alone already when both are known.
        Self {
            for_one: one + 2,
            for_two: one + two + 4,
            left,
        }
    }
}

/// How many times `count` is halved until one is left.
fn halvings(count: usize) -> u32 {
    count.next_power_of_two().ilog2()
}
