//! What a case brought to light.

use std::fmt;

use thiserror::Error;
use yw_extension::{CheckAnswer, Finding, Verdict};
use yw_extension_host::Called;

use crate::cases::{Expected, Outcome};

/// How many places are told of an answer that is told in one line.
const SHOWN: usize = 3;

/// One thing that is not as it has to be, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Amiss {
    /// The extension could not be called for the case.
    #[error("the case could not be tried: {0}")]
    NotTried(String),
    /// It was called and did not answer.
    #[error("it gave no answer: {why}")]
    NoAnswer {
        /// Why not.
        why: String,
        /// The beginning of what it printed beside its answer.
        errors: String,
    },
    /// It judged the work in another way than the case wants.
    #[error("it answered {came}, and the case wants '{wanted}'")]
    Outcome {
        /// How the work has to be judged.
        wanted: Outcome,
        /// How it was judged.
        came: Judged,
    },
    /// It does not tell of a place that the case names.
    #[error("it did not find {0}")]
    NotFound(Expected),
    /// It tells of a place that the case does not name.
    #[error("it found {0}, which the case does not name")]
    FoundBeside(Expected),
    /// It made a request that the case has no answer for.
    #[error("it asked a service for '{0}', and the case has no answer for that")]
    Unanswered(String),
    /// Two calls that are the same had two answers.
    #[error(
        "asked the same again it answered {again}, and before that {first}. An answer rests on the request and \
         the work, and not on the time, on chance or on what an earlier call left"
    )]
    NotTheSame {
        /// The first answer.
        first: Judged,
        /// The second one.
        again: Judged,
    },
    /// It does not pass over what it does not know.
    #[error(
        "with keys in the request that it does not know it answered {with_more}, and without them {first}. It has \
         to pass over them, as more keys can be added to the protocol"
    )]
    UnknownKeys {
        /// The answer without them.
        first: Judged,
        /// The answer with them.
        with_more: Judged,
    },
    /// The call after one that was broken off had another answer.
    #[error(
        "after a call that was stopped midway it answered {after}, and before that {first}. What a call keeps \
         for the next one has to be whole: write it under another name, and rename it at the end"
    )]
    AfterBreakOff {
        /// The answer before.
        first: Judged,
        /// The answer after.
        after: Judged,
    },
    /// The work was not the same afterwards.
    #[error("it changed the work. It may only read there, and has to write elsewhere")]
    WorkChanged,
    /// Something went on after it.
    #[error(
        "something that it started was still running after it {}. It has to wait for what it starts, and to end \
         that when it is stopped",
        if *was_stopped { "was stopped" } else { "ended" }
    )]
    LeftRunning {
        /// Whether it was stopped, and did not end by itself.
        was_stopped: bool,
    },
    /// It judged by a service that told it nothing.
    #[error(
        "it passed the work while the service that it asks {}. Without what it judges by, it has to answer \
         'incomplete' or 'broken'",
        if *was_silent { "gave no answer" } else { "refused every connection" }
    )]
    PassedWithoutService {
        /// Whether the service took the connection and said nothing.
        was_silent: bool,
    },
}

impl Amiss {
    /// What it is, in a word that stays the same.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::NotTried(_) => "not_tried",
            Self::NoAnswer { .. } => "no_answer",
            Self::Outcome { .. } => "other_outcome",
            Self::NotFound(_) => "not_found",
            Self::FoundBeside(_) => "found_beside",
            Self::Unanswered(_) => "unanswered_request",
            Self::NotTheSame { .. } => "not_the_same_again",
            Self::UnknownKeys { .. } => "unknown_keys",
            Self::AfterBreakOff { .. } => "after_break_off",
            Self::WorkChanged => "work_changed",
            Self::LeftRunning { .. } => "left_running",
            Self::PassedWithoutService { .. } => "passed_without_service",
        }
    }
}

/// What came of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judged {
    /// It answered.
    As {
        /// How it judged the work.
        outcome: Outcome,
        /// The places where it found a rule broken, in one order whatever its own is.
        places: Vec<Expected>,
        /// Its reason or its question, when it did not judge the work.
        said: Option<String>,
    },
    /// It did not answer, and why.
    Not(String),
}

impl Judged {
    pub(crate) fn of(called: &Called<CheckAnswer>) -> Self {
        let verdict = match called {
            Called::Answered(CheckAnswer { verdict }) => verdict,
            Called::Failed(fault) => return Self::Not(fault.to_string()),
            Called::OutOfTime => return Self::Not("its time was up".to_owned()),
            Called::Stopped => return Self::Not("it was stopped".to_owned()),
        };
        let without_places = |outcome, said| Self::As {
            outcome,
            places: Vec::new(),
            said,
        };
        match verdict {
            Verdict::Passed { .. } => without_places(Outcome::Passed, None),
            Verdict::Violated { findings, .. } => Self::As {
                outcome: Outcome::Violated,
                places: places_of(findings),
                said: None,
            },
            Verdict::Incomplete(why) => without_places(Outcome::Incomplete, Some(why.clone())),
            Verdict::Broken(why) => without_places(Outcome::Broken, Some(why.clone())),
            Verdict::Asks(what) => without_places(Outcome::Asks, Some(what.clone())),
        }
    }

    /// Whether `other` judges the same, in whatever words.
    pub(crate) fn is_as(&self, other: &Self) -> bool {
        let judged = |one: &Self| match one {
            Self::As {
                outcome, places, ..
            } => Some((*outcome, places.clone())),
            Self::Not(_) => None,
        };
        judged(self) == judged(other)
    }

    pub(crate) const fn has_passed(&self) -> bool {
        matches!(
            self,
            Self::As {
                outcome: Outcome::Passed,
                ..
            }
        )
    }
}

fn places_of(findings: &[Finding]) -> Vec<Expected> {
    let places = findings.iter().map(|finding| Expected {
        file: finding.file.clone(),
        line: finding.line,
        rule: finding.rule.clone(),
    });
    let mut places: Vec<Expected> = places.collect();
    places.sort();
    places
}

impl fmt::Display for Judged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (outcome, places, said) = match self {
            Self::Not(why) => return write!(f, "nothing ({why})"),
            Self::As {
                outcome,
                places,
                said,
            } => (outcome, places, said),
        };
        write!(f, "'{outcome}'")?;
        if let Some(said) = said {
            write!(f, " ({said})")?;
        }
        for (at, place) in places.iter().take(SHOWN).enumerate() {
            write!(f, "{} {place}", if at == 0 { " for" } else { "," })?;
        }
        match places.len().saturating_sub(SHOWN) {
            0 => Ok(()),
            more => write!(f, " and {more} more"),
        }
    }
}
