//! What becomes of the work a run left on its machine when its member has it deleted.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::bounded::at_most;
use super::foreign_line::ForeignLine;
use super::{KeptRun, RunReason, RunState};
use crate::claim::Claim;
use crate::commit::CommitSha;
use crate::review::PrRef;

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

/// Why the work of a run is not deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkStays {
    /// The run is not over.
    GoesOn,
    /// Its pull request is open: the work may have to go on.
    PullOpen {
        /// The pull request.
        pull: PrRef,
    },
}

impl KeptRun {
    /// Whether the work the run left on its machine may be deleted: it is over, and its pull request
    /// was not opened again after that, as the `claims` on its items tell, or the forge, which was
    /// `read_open` with a change of that instant.
    ///
    /// # Errors
    /// [`WorkStays`] with what the work is still for.
    pub fn may_lose_its_work(
        &self,
        claims: &[Claim],
        read_open: Option<OffsetDateTime>,
    ) -> Result<(), WorkStays> {
        let state = self.report.standing.state;
        if !state.is_over() {
            return Err(WorkStays::GoesOn);
        }
        let shown = self.report.story.as_ref().map(|story| &story.pull);
        let Some(pull) = shown.filter(|_| state != RunState::Merged) else {
            return Ok(());
        };
        let is_in_review = claims.iter().any(|claim| claim.state.records(pull));
        let is_reopened = read_open.is_some_and(|at| self.ended_at.is_none_or(|ended| at > ended));
        if is_in_review || is_reopened {
            return Err(WorkStays::PullOpen { pull: pull.clone() });
        }
        Ok(())
    }
}
