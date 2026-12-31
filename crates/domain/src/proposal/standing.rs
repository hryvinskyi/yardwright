//! Where a proposal stands, as everybody in the project is told of it.

use serde::{Deserialize, Serialize};

use super::{Approval, Proposal, ProposalEnd, ProposalState};

/// Where a proposal stands, without anybody's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalPlace {
    /// Nobody decided on it yet.
    Waiting,
    /// It is approved, and nothing was done outside.
    Approved,
    /// Something may have been done outside.
    Publishing,
    /// The request was accepted outside, and the version does not work there yet.
    Taken,
    /// The version works there.
    Published,
    /// It came to an end, and the approved version is not known to work there.
    Failed,
    /// Whoever may approve it did not.
    Declined,
    /// It was taken back before anything was done.
    Withdrawn,
}

/// What everybody is told anew when it changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProposalStands {
    /// Where the proposal is.
    pub place: ProposalPlace,
    /// The approval that it has. Another one can take its place when it does not count any more.
    pub approval: Option<Approval>,
}

impl Proposal {
    /// Where it stands.
    pub const fn stands(&self) -> ProposalStands {
        let place = match &self.state {
            ProposalState::Waiting => ProposalPlace::Waiting,
            ProposalState::Approved { .. } => ProposalPlace::Approved,
            ProposalState::Publishing { taken: None, .. } => ProposalPlace::Publishing,
            ProposalState::Publishing { taken: Some(_), .. } => ProposalPlace::Taken,
            ProposalState::Closed(closing) => match closing.end {
                ProposalEnd::Declined { .. } => ProposalPlace::Declined,
                ProposalEnd::Withdrawn { .. } => ProposalPlace::Withdrawn,
                ProposalEnd::Published { .. } => ProposalPlace::Published,
                ProposalEnd::Failed { .. } => ProposalPlace::Failed,
            },
        };
        ProposalStands {
            place,
            approval: self.approval(),
        }
    }
}
