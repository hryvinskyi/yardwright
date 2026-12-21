//! A run and the steps it goes through.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;

use crate::limits::{Limit, Limits, Spent};
use crate::outcome::{Checks, Decision, Review};
use crate::report::Questions;
use crate::state::{Assignment, Failure, State};

/// A run's key: made on the machine it runs on, given to its agents in their environment, and the
/// name of its directory there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunKey(String);

/// Why a text is not a run's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RunKeyError {
    /// The text is not 1 to 32 lowercase letters, digits and `-`, starting with a letter or digit.
    #[error(
        "a run's key is 1 to 32 lowercase letters, digits and '-', starting with a letter or digit"
    )]
    Malformed,
}

impl RunKey {
    /// The longest key, in characters.
    pub const MAX_CHARS: usize = 32;

    /// Parses a key.
    ///
    /// # Errors
    /// [`RunKeyError::Malformed`] for a text that could not be a file name everywhere.
    pub fn parse(text: &str) -> Result<Self, RunKeyError> {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        if text.len() <= Self::MAX_CHARS
            && text.starts_with(plain)
            && text.chars().all(|c| plain(c) || c == '-')
        {
            Ok(Self(text.to_owned()))
        } else {
            Err(RunKeyError::Malformed)
        }
    }

    /// The key as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where a run's work is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workplace {
    /// The directory of its tree.
    pub tree: PathBuf,
    /// The branch the work is on.
    pub branch: BranchName,
    /// The commit the work starts from.
    pub base: CommitSha,
}

/// What happened to a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Its tree and its claim are ready.
    Prepared(Workplace),
    /// The agent finished.
    Implemented,
    /// The agent asks these before it can go on.
    Asked(Questions),
    /// The person who runs it answered the questions, in these words.
    Answered(String),
    /// The checks ran.
    Checked(Checks),
    /// The reviewer answered, and left the work as it was.
    Reviewed(Review),
    /// A rebase onto this commit changed the work, so its checks no longer say anything.
    Rebased(CommitSha),
    /// The pull request is open.
    Published(PrRef),
    /// The pull request was merged.
    Merged,
    /// The pull request was closed without a merge.
    Closed,
    /// The work cannot go on.
    Failed(Failure),
    /// A person stopped the run.
    Stopped,
}

impl Step {
    /// What happened, as a refusal names it.
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Prepared(_) => "prepared",
            Self::Implemented => "implemented",
            Self::Asked(_) => "asked",
            Self::Answered(_) => "answered",
            Self::Checked(_) => "checked",
            Self::Reviewed(_) => "reviewed",
            Self::Rebased(_) => "rebased",
            Self::Published(_) => "published",
            Self::Merged => "merged",
            Self::Closed => "closed",
            Self::Failed(_) => "failed",
            Self::Stopped => "stopped",
        }
    }
}

/// A step that a run in this state cannot take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a run that is {state} cannot be {step}")]
pub struct StepRefused {
    /// Where the run stands.
    pub state: &'static str,
    /// What was said to have happened.
    pub step: &'static str,
}

/// Questions an agent asked and the answer of the person who runs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exchange {
    /// What it asked.
    pub questions: Questions,
    /// What it was told.
    pub answer: String,
}

/// One attempt to take an item to a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    key: RunKey,
    item: ItemId,
    limits: Limits,
    spent: Spent,
    fixes: u32,
    workplace: Option<Workplace>,
    checks: Option<Checks>,
    review: Option<Review>,
    /// How many times the agent asked.
    #[serde(default)]
    asked: u32,
    /// The questions it asked last and their answer, until it worked on them.
    #[serde(default)]
    exchange: Option<Exchange>,
    state: State,
}

impl Run {
    /// A run of `item` that has done nothing yet.
    pub fn new(key: RunKey, item: ItemId, limits: Limits) -> Self {
        Self {
            key,
            item,
            limits,
            spent: Spent::default(),
            fixes: 0,
            workplace: None,
            checks: None,
            review: None,
            asked: 0,
            exchange: None,
            state: State::Preparing,
        }
    }

    /// The run after `step`, which took `spent`.
    ///
    /// Work that fails its checks or its review goes back to the agent while a fix round is left,
    /// and ends the run when none is.
    ///
    /// A run that still works after the step ends there when its time is up, or when its money is
    /// and its next work is an agent's: checking and publishing cost none, so work already paid for
    /// is still checked, and approved work published. A step that ends the work stands, whatever it
    /// took, so an open pull request is never lost to a limit.
    ///
    /// # Errors
    /// [`StepRefused`] when a run in this state cannot take the step; the run is as it was.
    pub fn after(&self, step: Step, spent: Spent) -> Result<Self, StepRefused> {
        let mut next = self.clone();
        next.state = match (&self.state, step) {
            (State::Preparing, Step::Prepared(workplace)) => {
                next.workplace = Some(workplace);
                State::Implementing(Assignment::Item)
            }
            (State::Implementing(_), Step::Implemented) => {
                next.checks = None;
                next.review = None;
                next.exchange = None;
                State::Checking
            }
            (State::Implementing(_), Step::Asked(questions)) => {
                next.asked += 1;
                State::WaitingForAnswer(questions)
            }
            (State::WaitingForAnswer(questions), Step::Answered(answer)) => {
                next.exchange = Some(Exchange {
                    questions: questions.clone(),
                    answer,
                });
                State::Implementing(Assignment::Answers)
            }
            (State::Checking, Step::Checked(checks)) => {
                let passed = checks.passed();
                next.checks = Some(checks);
                if passed {
                    State::Reviewing
                } else {
                    next.back_to_the_agent(Assignment::FailedChecks)
                }
            }
            (State::Rechecking, Step::Checked(checks)) => {
                let passed = checks.passed();
                next.checks = Some(checks);
                if passed {
                    State::Publishing
                } else {
                    next.back_to_the_agent(Assignment::FailedChecks)
                }
            }
            (State::Reviewing, Step::Reviewed(review)) => {
                let decision = review.decision();
                next.review = Some(review);
                match decision {
                    Decision::Approve => State::Publishing,
                    Decision::Revise => next.back_to_the_agent(Assignment::Findings),
                }
            }
            (State::Publishing, Step::Rebased(base)) => {
                if let Some(workplace) = &mut next.workplace {
                    workplace.base = base;
                }
                next.checks = None;
                State::Rechecking
            }
            (State::Publishing, Step::Published(pr)) => State::WaitingForPerson(pr),
            (State::WaitingForPerson(pr), Step::Merged) => State::Merged(pr.clone()),
            (State::WaitingForPerson(pr), Step::Closed) => State::Rejected(pr.clone()),
            (state, Step::Failed(failure)) if state.is_open() => State::Failed(failure),
            (state, Step::Stopped) if state.is_open() => State::Stopped,
            (state, step) => {
                return Err(StepRefused {
                    state: state.name(),
                    step: step.name(),
                });
            }
        };
        next.spent = self.spent.plus(spent);
        if next.state.is_working() && next.limits.out_of_time(next.spent) {
            next.state = State::Failed(Failure::Limit(Limit::Time));
        } else if next.state.is_an_agents() && next.limits.out_of_budget(next.spent) {
            next.state = State::Failed(Failure::Limit(Limit::Budget));
        }
        Ok(next)
    }

    /// The state of work that goes back with `assignment`: one fix round used, or the run's end
    /// when none is left.
    fn back_to_the_agent(&mut self, assignment: Assignment) -> State {
        if self.fixes == self.limits.fix_rounds() {
            return State::Failed(Failure::NoRoundsLeft);
        }
        self.fixes += 1;
        State::Implementing(assignment)
    }

    /// The run's key.
    pub const fn key(&self) -> &RunKey {
        &self.key
    }

    /// The item it is an attempt at.
    pub const fn item(&self) -> ItemId {
        self.item
    }

    /// What it may take.
    pub const fn limits(&self) -> Limits {
        self.limits
    }

    /// What it took.
    pub const fn spent(&self) -> Spent {
        self.spent
    }

    /// How many fix rounds it used.
    pub const fn fixes(&self) -> u32 {
        self.fixes
    }

    /// Where its work is; none until it is prepared.
    pub const fn workplace(&self) -> Option<&Workplace> {
        self.workplace.as_ref()
    }

    /// What the checks said of the work as it is; none while the work is newer than they are. While
    /// the agent fixes the work, what they said of the work it fixes.
    pub const fn checks(&self) -> Option<&Checks> {
        self.checks.as_ref()
    }

    /// What the reviewer said of the work, kept when a rebase changes only what it stands on.
    pub const fn review(&self) -> Option<&Review> {
        self.review.as_ref()
    }

    /// Where it stands.
    /// How many times the agent asked the person who runs it.
    pub const fn asked(&self) -> u32 {
        self.asked
    }

    /// The questions the agent asked last and their answer, until it worked on them.
    pub const fn exchange(&self) -> Option<&Exchange> {
        self.exchange.as_ref()
    }

    pub const fn state(&self) -> &State {
        &self.state
    }
}

impl std::fmt::Display for RunKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<RunKey> for String {
    fn from(key: RunKey) -> Self {
        key.0
    }
}

impl TryFrom<String> for RunKey {
    type Error = RunKeyError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}
