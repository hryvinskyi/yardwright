//! Whether a candidate holds, and what breaks it when it does not.

use serde::{Deserialize, Serialize};

use crate::attempts::{Attempts, Halt};
use crate::change::ChangeName;
use crate::composition::{Candidate, Places};
use crate::narrowing::{Narrowed, Narrowing};
use crate::trial::{Failure, Judged, Outcome, Purpose, StepEnd, Trial, Trials};

/// What is known of a candidate once it was examined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Examined {
    /// Whether it holds.
    pub verdict: Verdict,
    /// Every trial that this rests on.
    pub trials: Vec<Trial>,
}

/// Whether a candidate holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Verdict {
    /// All its changes join, and no command has anything against the result.
    Passed,
    /// Nothing is known of it: what the trials need was not there.
    NoAnswer {
        /// What was not there, for a person to read.
        why: String,
    },
    /// A failure was there, and then not, on the same changes. So nothing that was checked can be trusted.
    Unsteady {
        /// The failure.
        failure: Failure,
        /// The changes.
        changes: Vec<ChangeName>,
    },
    /// The failure is on the base too, so it says nothing of the changes.
    BaseFails {
        /// The failure.
        failure: Failure,
    },
    /// Its changes break it.
    Broken {
        /// The failure whose cause was looked for: the first.
        failure: Failure,
        /// The commands that failed as well, and whose cause was not.
        also_failed: Vec<String>,
        /// The changes that cause it.
        found: Found,
    },
}

/// Changes that show a failure together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// The changes, in the order in which they are joined.
    pub changes: Vec<ChangeName>,
    /// Those of them that another one needs, so that the other was not tried without them.
    pub needed: Vec<ChangeName>,
    /// Whether the failure was seen twice on just these changes.
    pub comes_back: bool,
    /// What was not shown to be needed for the failure.
    pub unproven: Vec<Removal>,
    /// Why it was not looked for further.
    pub stopped: Option<Stopped>,
}

impl Found {
    /// Whether the failure is there with these changes and with no fewer of them.
    pub const fn is_minimal(&self) -> bool {
        self.comes_back && self.unproven.is_empty()
    }
}

impl Verdict {
    /// Whether [`examine`] can find out more once it knows the `trials` that this rests on: some that it
    /// takes were not made, or had no answer.
    pub fn is_open(&self, trials: &[Trial]) -> bool {
        let no_answer = |trial: &Trial| matches!(trial.outcome, Outcome::NoAnswer { .. });
        match self {
            Self::NoAnswer { .. } => true,
            Self::Broken { found, .. } => {
                found.stopped.is_some() || (!found.is_minimal() && trials.iter().any(no_answer))
            }
            Self::Passed | Self::Unsteady { .. } | Self::BaseFails { .. } => false,
        }
    }
}

/// Changes without which the failure may still be there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removal {
    /// The changes to leave out: one, with all that need it.
    pub without: Vec<ChangeName>,
    /// The trial that did not tell; none when it was not made.
    pub trial: Option<u32>,
}

/// Why no more was tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    /// As many trials were made as may be.
    Trials,
    /// The time was up.
    Time,
    /// Trials in a row had no answer.
    NoAnswers,
}

/// Tries `candidate` with `trials`. A failure is tried again, then looked for on the base, and only then in
/// the changes. Commands run in `most` trials at most, those `known` from before not counted. Of these, only
/// the ones that are [`still_telling`](crate::still_telling) count.
///
/// # Errors
/// That of `trials`. What ended before it was kept.
pub fn examine<T: Trials>(
    candidate: &Candidate,
    trials: &mut T,
    known: Vec<Trial>,
    most: u32,
) -> Result<Examined, T::Error> {
    let mut attempts = Attempts::new(candidate, trials, known, most);
    let verdict = verdict_of(&mut attempts)?;
    Ok(Examined {
        verdict,
        trials: attempts.into_ended(),
    })
}

fn verdict_of<T: Trials>(attempts: &mut Attempts<'_, T>) -> Result<Verdict, T::Error> {
    let candidate = attempts.candidate();
    let all = candidate.all();
    let whole = match attempts.run(&all, Purpose::Whole) {
        Ok(outcome) => outcome,
        Err(Halt::Stopped(why)) => return Ok(no_answer(attempts, why)),
        Err(Halt::Failed(error)) => return Err(error),
    };
    if let Outcome::NoAnswer { why } = whole {
        return Ok(Verdict::NoAnswer { why });
    }
    let Some(failure) = Failure::first_of(&whole) else {
        return Ok(Verdict::Passed);
    };
    match before_narrowing(attempts, &all, &failure) {
        Ok(Some(verdict)) => return Ok(verdict),
        Ok(None) => {}
        Err(Halt::Stopped(why)) => return Ok(no_answer(attempts, why)),
        Err(Halt::Failed(error)) => return Err(error),
    }
    Ok(match Narrowing::new(attempts, &failure).find()? {
        Narrowed::Found(found) => Verdict::Broken {
            also_failed: also_failed(&whole, &failure),
            failure,
            found,
        },
        Narrowed::Unsteady(places) => Verdict::Unsteady {
            failure,
            changes: candidate.names(&places),
        },
    })
}

/// What a failure of all changes turns out to be before any of them is suspected; nothing when they are to
/// be narrowed down.
fn before_narrowing<T: Trials>(
    attempts: &mut Attempts<'_, T>,
    all: &Places,
    failure: &Failure,
) -> Result<Option<Verdict>, Halt<T::Error>> {
    let has_started = match failure {
        // The same changes join the same way every time, and the base joins nothing.
        Failure::Conflict { .. } => return Ok(None),
        Failure::Step { has_started, .. } => *has_started,
    };
    let again = attempts.run(all, Purpose::WholeAgain)?;
    if let Outcome::NoAnswer { why } = again {
        return Ok(Some(Verdict::NoAnswer { why }));
    }
    if failure.judge(&again) != Judged::There {
        return Ok(Some(Verdict::Unsteady {
            failure: failure.clone(),
            changes: attempts.candidate().names(all),
        }));
    }
    let base = attempts.run(&Places::new(), Purpose::Base)?;
    if let Outcome::NoAnswer { why } = base {
        return Ok(Some(Verdict::NoAnswer { why }));
    }
    Ok(match failure.judge(&base) {
        Judged::There if has_started => Some(Verdict::BaseFails {
            failure: failure.clone(),
        }),
        Judged::There => Some(Verdict::NoAnswer {
            why: "a program that a command names is not on this machine, with the changes or without them"
                .to_owned(),
        }),
        Judged::Unclear if !has_started && !failure.is_started_in(&base) => {
            Some(Verdict::NoAnswer {
                why: "a program that a command names could not be started, and the base ended before it \
                      showed whether this machine has the program"
                    .to_owned(),
            })
        }
        Judged::Gone | Judged::Unclear => {
            attempts.tell_ahead();
            None
        }
    })
}

/// What is said of a candidate when nothing was tried after `why` that could lay a failure to its changes.
fn no_answer<T: Trials>(attempts: &Attempts<'_, T>, why: Stopped) -> Verdict {
    let said = attempts.last().and_then(|trial| match &trial.outcome {
        Outcome::NoAnswer { why } => Some(why.clone()),
        Outcome::Ran { .. } | Outcome::Joined { .. } | Outcome::Conflict { .. } => None,
    });
    let why = said.unwrap_or_else(|| {
        let ended = match why {
            Stopped::Trials => "the trials were used up",
            Stopped::Time => "the time was up",
            Stopped::NoAnswers => "trials in a row had no answer",
        };
        format!("{ended} before it was known whether the changes break a check")
    });
    Verdict::NoAnswer { why }
}

/// The commands of `outcome` that failed beside `failure`.
fn also_failed(outcome: &Outcome, failure: &Failure) -> Vec<String> {
    let Outcome::Ran { steps, .. } = outcome else {
        return Vec::new();
    };
    let failed = steps.iter().filter(|ran| match ran.end {
        StepEnd::Passed => false,
        StepEnd::NotStarted | StepEnd::Failed { .. } => true,
    });
    let others = failed.filter(|ran| match failure {
        Failure::Step { step, .. } => ran.step != *step,
        Failure::Conflict { .. } => true,
    });
    others.map(|ran| ran.step.clone()).collect()
}

#[cfg(test)]
#[path = "examining_tests.rs"]
mod tests;
