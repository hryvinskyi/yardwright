//! What a check of an item's work came to: the outcome a member records, and whether it still
//! speaks of the work as it stands.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::error::ItemError;
use super::hold::Hold;
use super::values::{HoldText, QaSummary};
use crate::commit::CommitSha;
use crate::ids::{HoldId, MemberId};

/// What a check came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QaResult {
    /// The work does what it should.
    Passed,
    /// It does not.
    Failed,
    /// It could not be told.
    Blocked,
}

impl QaResult {
    /// Every result.
    pub const ALL: [Self; 3] = [Self::Passed, Self::Failed, Self::Blocked];

    /// The stable name (`passed`, `failed`, `blocked`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
        }
    }

    /// Parses a result by its stable name.
    ///
    /// # Errors
    /// [`ItemError::QaResult`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        Self::ALL
            .into_iter()
            .find(|result| result.as_str() == text)
            .ok_or(ItemError::QaResult)
    }
}

impl fmt::Display for QaResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a member says a check came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaReport {
    /// The result.
    pub result: QaResult,
    /// The commit that was checked, when it is said.
    pub commit: Option<CommitSha>,
    /// What the check found.
    pub summary: QaSummary,
    /// What a person has to decide, when somebody does.
    pub needs_person: Option<HoldText>,
}

/// The outcome an item keeps: the last one told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaOutcome {
    /// What was said.
    pub report: QaReport,
    /// The hold it put on the item for a person to decide. The item's holds say whether it still
    /// stands.
    pub hold: Option<HoldId>,
    /// Who told it.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
    /// Whether the item went back to work after it.
    pub went_back: bool,
}

/// Where a pull request of a work is: the commit it is at while it is open, or was at when it was
/// merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullHead {
    /// Its last commit.
    pub commit: CommitSha,
    /// When it was merged; `None` while it is open.
    pub merged_at: Option<OffsetDateTime>,
}

/// Whether an outcome speaks of the work as it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QaStanding {
    /// It does, as far as anybody can tell.
    Current,
    /// It is about another commit than any the pull requests of the work are at, or were merged at.
    OtherCommit,
    /// The work went on after it.
    WentBack,
}

impl QaOutcome {
    /// Whether it speaks of the work as it stands, given where the open and the merged pull requests
    /// of the work are known to be. Of several, one at the commit is enough. An outcome is taken at
    /// its word when it names no commit, and when every pull request had been merged before it was
    /// told: what is checked then is what the merges became part of, at a commit of its own.
    pub fn standing(&self, heads: &[PullHead]) -> QaStanding {
        if self.went_back {
            return QaStanding::WentBack;
        }
        let elsewhere = self.report.commit.as_ref().is_some_and(|checked| {
            let still_open_then =
                |head: &PullHead| head.merged_at.is_none_or(|merged| merged > self.at);
            heads.iter().any(still_open_then)
                && !heads.iter().any(|head| head.commit.names_same(checked))
        });
        if elsewhere {
            QaStanding::OtherCommit
        } else {
            QaStanding::Current
        }
    }

    /// Whether `by` saying `report` now, while `holds` are on the item, says this outcome once more:
    /// the same words of the same member, and nothing came of them yet.
    pub(super) fn is_told_again(&self, report: &QaReport, by: MemberId, holds: &[Hold]) -> bool {
        let stands = self
            .hold
            .is_none_or(|own| holds.iter().any(|hold| hold.id == own));
        !self.went_back && stands && self.by == by && self.report == *report
    }
}

#[cfg(test)]
#[path = "qa_tests.rs"]
mod tests;
