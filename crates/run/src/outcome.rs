//! What the checks and the reviewer say of the work.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_domain::paths::RelPath;
use yw_domain::run::output::OutputNumber;

use crate::pipeline::Expect;

/// One check after it ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// Its name in the project's configuration.
    pub name: String,
    /// How a command had to end for the work to hold.
    #[serde(default, skip_serializing_if = "Expect::is_usual")]
    pub expect: Expect,
    /// Whether it ended so.
    pub passed: bool,
    /// The last lines it printed.
    pub output: String,
    /// Where all it printed is among the outputs of the run; `None` when it ran elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<OutputNumber>,
    /// The program that judged the work; `None` for a command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<JudgedBy>,
}

/// A program that is plugged in and judged the work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgedBy {
    /// What tells it from other programs.
    pub extension: String,
    /// Its version.
    pub version: String,
    /// The version of the calls that it was spoken to by.
    pub protocol: u32,
    /// What it looked at, in its words.
    pub covered: String,
}

/// The project's checks after they ran: one at least, since work nothing checked is not checked
/// work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Check>", into = "Vec<Check>")]
pub struct Checks(Vec<Check>);

/// Why a list of checks says nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ChecksError {
    /// No check ran.
    #[error("no check ran, so nothing says whether the work holds")]
    NoneRan,
}

impl Checks {
    /// The checks that ran, in their order.
    ///
    /// # Errors
    /// [`ChecksError::NoneRan`] for an empty list.
    pub fn new(checks: Vec<Check>) -> Result<Self, ChecksError> {
        if checks.is_empty() {
            return Err(ChecksError::NoneRan);
        }
        Ok(Self(checks))
    }

    /// Every check, in the order they ran.
    pub fn all(&self) -> &[Check] {
        &self.0
    }

    /// Whether every check ended as it had to.
    pub fn passed(&self) -> bool {
        self.0.iter().all(|check| check.passed)
    }
}

/// What a reviewer decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// The work may be published.
    Approve,
    /// The work goes back.
    Revise,
}

/// One thing a reviewer found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// The file, from the repository's root.
    pub file: RelPath,
    /// The line, counted from 1.
    pub line: u32,
    /// What fails there.
    pub problem: String,
}

/// The finding on a line of Markdown.
impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}:{}`: {}", self.file, self.line, self.problem.trim())
    }
}

/// A reviewer's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ReviewRecord", into = "ReviewRecord")]
pub struct Review {
    decision: Decision,
    findings: Vec<Finding>,
}

/// Why a reviewer's answer cannot be followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ReviewError {
    /// It sends the work back and names nothing to change.
    #[error("the review asks for changes and names none")]
    NothingToRevise,
}

impl Review {
    /// A reviewer's `decision` with what they found. An approval may carry findings: they are
    /// remarks for the person who merges.
    ///
    /// # Errors
    /// [`ReviewError::NothingToRevise`] for a `Revise` with no finding.
    pub fn new(decision: Decision, findings: Vec<Finding>) -> Result<Self, ReviewError> {
        if decision == Decision::Revise && findings.is_empty() {
            return Err(ReviewError::NothingToRevise);
        }
        Ok(Self { decision, findings })
    }

    /// What was decided.
    pub const fn decision(&self) -> Decision {
        self.decision
    }

    /// What was found, in the reviewer's order.
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }
}

impl From<Checks> for Vec<Check> {
    fn from(checks: Checks) -> Self {
        checks.0
    }
}

impl TryFrom<Vec<Check>> for Checks {
    type Error = ChecksError;

    fn try_from(checks: Vec<Check>) -> Result<Self, Self::Error> {
        Self::new(checks)
    }
}

/// A review as it is stored, read back through [`Review::new`].
#[derive(Clone, Serialize, Deserialize)]
struct ReviewRecord {
    decision: Decision,
    findings: Vec<Finding>,
}

impl From<Review> for ReviewRecord {
    fn from(review: Review) -> Self {
        Self {
            decision: review.decision,
            findings: review.findings,
        }
    }
}

impl TryFrom<ReviewRecord> for Review {
    type Error = ReviewError;

    fn try_from(record: ReviewRecord) -> Result<Self, Self::Error> {
        Self::new(record.decision, record.findings)
    }
}
