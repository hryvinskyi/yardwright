//! What becomes of the work a run left on its machine when its member has it deleted.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::bounded::at_most;
use super::foreign_line::ForeignLine;
use super::start_point::{BeganFrom, PullWay};
use super::{KeptRun, RunReason, RunState};
use crate::claim::Claim;
use crate::commit::CommitSha;
use crate::review::{PrRef, Review};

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
    /// Whether the work the run left on its machine may be deleted: it is over, and its pull request is
    /// not open, as the `claims` on its items tell, or the forge, which was `read_open` with a change of
    /// that instant. A run that went on in a pull request that was there before it, and published
    /// nothing, has that one.
    ///
    /// # Errors
    /// [`WorkStays`] with what the work is still for.
    pub fn may_lose_its_work(
        &self,
        claims: &[Claim],
        read_open: Option<OffsetDateTime>,
    ) -> Result<(), WorkStays> {
        let read_open = match self.report.standing.state {
            RunState::Preparing
            | RunState::Implementing
            | RunState::Checking
            | RunState::Rechecking
            | RunState::Reviewing
            | RunState::Publishing
            | RunState::WaitingForCi
            | RunState::WaitingForPerson
            | RunState::WaitingForAnswer => return Err(WorkStays::GoesOn),
            RunState::Merged => return Ok(()),
            // The close ended the run, and the forge may have been read last before that.
            RunState::Rejected => {
                read_open.filter(|at| self.ended_at.is_none_or(|ended| *at > ended))
            }
            RunState::Stopped | RunState::Failed | RunState::Answered => read_open,
        };
        let open = match &self.report.story {
            Some(story) => {
                let is_in_review = claims.iter().any(|claim| claim.state.records(&story.pull));
                (is_in_review || read_open.is_some()).then_some(&story.pull)
            }
            None => self.went_on_in(claims),
        };
        open.map_or(Ok(()), |pull| {
            Err(WorkStays::PullOpen { pull: pull.clone() })
        })
    }

    /// The pull request the run went on in, when one of `claims` has it in review. The run knows it by
    /// its number alone, and the claim says of which repository.
    fn went_on_in<'a>(&self, claims: &'a [Claim]) -> Option<&'a PrRef> {
        let went_on_in = match self.report.began.as_ref()?.from.as_ref()? {
            BeganFrom::Pull {
                number,
                way: PullWay::GoOn,
            } => number.get(),
            BeganFrom::Pull {
                way: PullWay::Beside,
                ..
            }
            | BeganFrom::Run(_) => return None,
        };
        claims
            .iter()
            .filter_map(|claim| claim.state.review())
            .flat_map(Review::prs)
            .find(|pull| pull.number() == went_on_in)
    }
}
