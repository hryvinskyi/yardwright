//! What becomes of the work a run left on its machine when its member has it deleted.

use serde::{Deserialize, Serialize};

use super::RunReason;
use super::bounded::at_most;
use super::foreign_line::ForeignLine;
use crate::commit::CommitSha;

/// How the deletion of a run's work stands: its trees, its branch on that machine and what its programs
/// printed. The run itself, and its branch on the forge, stay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "standing", rename_all = "snake_case")]
pub enum WorkDeletion {
    /// It is being deleted; the next answer may tell.
    Deleting,
    /// It is gone, also when it was before.
    Deleted,
    /// Nothing was deleted, as its branch has commits that are nowhere else.
    OnlyHere {
        /// The commit the branch is at. Whoever agrees to lose the commits names it.
        tip: CommitSha,
        /// The commits, the latest first: [`LostCommit::MAX_NAMED`] at most.
        #[serde(deserialize_with = "at_most::<{ LostCommit::MAX_NAMED }, _, _>")]
        commits: Vec<LostCommit>,
        /// How many more there are.
        more: u32,
    },
    /// Not all of it was deleted.
    Kept {
        /// Why.
        why: RunReason,
    },
}

/// A commit that a deletion would lose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostCommit {
    /// The commit.
    pub commit: CommitSha,
    /// The first line of its message.
    pub title: ForeignLine,
}

impl LostCommit {
    /// The most commits that are named.
    pub const MAX_NAMED: usize = 20;
}
