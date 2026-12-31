//! What a candidate lacks of the version that was published to the same recipient before it.

use serde::{Deserialize, Serialize};

use super::content::ProposedCandidate;
use super::words::{CandidateDigest, ProposedName};
use crate::commit::CommitSha;
use crate::run::foreign_line::ForeignLine;

/// What the version published last brought and a candidate does not hold, as far as the machine that
/// proposed the candidate could tell from the commits. A change that was taken out again by a later commit
/// counts as held, since its own commits are there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    /// The candidate which that version was.
    pub since: CandidateDigest,
    /// What that version stood on, unless the candidate holds it.
    pub base: Option<LeftBase>,
    /// The changes of that version which the candidate does not hold, in their order there.
    pub changes: Vec<LeftChange>,
}

/// What the version before stood on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftBase {
    /// What it was called.
    pub name: ProposedName,
    /// The commit that this name stood for.
    #[serde(deserialize_with = "crate::commit::read_full")]
    pub commit: CommitSha,
    /// What is known of it.
    pub how: HowLeft,
}

/// A change of the version before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftChange {
    /// What the project calls it.
    pub name: ProposedName,
    /// The commit that brought it.
    #[serde(deserialize_with = "crate::commit::read_full")]
    pub revision: CommitSha,
    /// What it is about. It may be empty.
    pub title: ForeignLine,
    /// What is known of it.
    pub how: HowLeft,
}

/// What is known of something that a candidate does not hold as it was published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HowLeft {
    /// Joining it would add to the candidate.
    Missing,
    /// The candidate holds a change of the same name, at a commit that does not hold this one.
    OtherRevision,
    /// It is not known whether the candidate holds it.
    Unclear,
}

impl LeftOut {
    /// Whether the candidate holds everything.
    pub const fn is_nothing(&self) -> bool {
        self.base.is_none() && self.changes.is_empty()
    }

    /// Whether something is not known to be there, and nothing is known to be missing.
    pub fn is_only_unclear(&self) -> bool {
        let base = self.base.iter().map(|base| base.how);
        let mut parts = base.chain(self.changes.iter().map(|change| change.how));
        !self.is_nothing() && parts.all(|how| how == HowLeft::Unclear)
    }

    /// Whether it names more changes than a candidate has.
    pub(super) fn is_too_much(&self) -> bool {
        self.changes.len() > ProposedCandidate::MOST_CHANGES
    }
}
