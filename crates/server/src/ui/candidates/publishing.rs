//! What the scripts of the page need to let whoever looks publish a proposal from one of their machines.

use serde::Serialize;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{Proposal, ProposedCandidate};

/// A proposal that whoever looks at it may publish now.
pub struct PublishHere {
    pub proposal: ProposalId,
    /// The whole id of the candidate.
    pub candidate: String,
    /// Whether something was begun outside, or may have been.
    pub goes_on: bool,
    /// What a question before the publication names, as JSON.
    pub names: String,
}

/// What a person reads before they publish a candidate.
#[derive(Serialize)]
struct Names<'a> {
    name: &'a str,
    recipient: &'a str,
    changes: Vec<&'a str>,
    commit: &'a CommitSha,
}

impl PublishHere {
    pub fn of(proposal: &Proposal) -> Option<Self> {
        let ProposedCandidate {
            candidate,
            name,
            recipient,
            changes,
            commit,
            ..
        } = &proposal.proposed;
        let names = Names {
            name: name.as_str(),
            recipient: recipient.as_str(),
            changes: changes.iter().map(|change| change.name.as_str()).collect(),
            commit,
        };
        Some(Self {
            proposal: proposal.id,
            candidate: candidate.to_string(),
            goes_on: proposal.done_outside().is_some(),
            names: serde_json::to_string(&names).ok()?,
        })
    }
}
