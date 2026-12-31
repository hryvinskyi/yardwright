//! What the events of candidates tell that were put before those who may approve them.

use serde::{Deserialize, Serialize};

use crate::ids::{MemberId, ProposalId};
use crate::proposal::{CandidateDigest, Proposal, ProposalPlace, ProposalStands};
use crate::recipient::RecipientName;

/// A candidate was proposed, or its proposal stands elsewhere than before. Carries nobody's words and
/// nothing of what the candidate is made of: a reader without a right to the proposal sees the event too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateMoved {
    /// The proposal.
    pub proposal: ProposalId,
    /// The candidate.
    pub candidate: CandidateDigest,
    /// Where it is to go.
    pub recipient: RecipientName,
    /// Whose doing it is.
    pub by: MemberId,
    /// Where the proposal stands now.
    pub to: ProposalPlace,
}

impl CandidateMoved {
    /// What is told of the `proposal` after `by` did something with it; `None` when it stands as `before`.
    pub fn since(
        before: Option<ProposalStands>,
        proposal: &Proposal,
        by: MemberId,
    ) -> Option<Self> {
        let now = proposal.stands();
        (before != Some(now)).then(|| Self {
            proposal: proposal.id,
            candidate: proposal.proposed.candidate.clone(),
            recipient: proposal.proposed.recipient.clone(),
            by,
            to: now.place,
        })
    }
}
