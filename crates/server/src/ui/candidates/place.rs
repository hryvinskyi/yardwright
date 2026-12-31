//! Where a proposal stands, as a mark on the page.

use yw_domain::proposal::{Proposal, ProposalEnd, ProposalPlace};

/// What the version is called where the candidate of `proposal` was published.
pub fn published_as(proposal: &Proposal) -> Option<String> {
    match &proposal.closing()?.end {
        ProposalEnd::Published { version, .. } => Some(version.to_string()),
        ProposalEnd::Declined { .. }
        | ProposalEnd::Withdrawn { .. }
        | ProposalEnd::Failed { .. } => None,
    }
}

/// The mark of a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceView {
    /// Where it stands, in a few words.
    pub words: &'static str,
    /// The class of the mark that says whether somebody has to look.
    pub tone: &'static str,
}

impl PlaceView {
    /// The mark of `proposal`, whose approval still counts when `is_approval_standing`.
    pub fn of(proposal: &Proposal, is_approval_standing: bool) -> Self {
        let place = proposal.stands().place;
        let words = match place {
            ProposalPlace::Waiting => tr!("waits for approval"),
            ProposalPlace::Approved if is_approval_standing => tr!("approved"),
            ProposalPlace::Approved => tr!("needs another approval"),
            ProposalPlace::Publishing => tr!("being published"),
            ProposalPlace::Taken => tr!("accepted, not live yet"),
            ProposalPlace::Published => tr!("published"),
            ProposalPlace::Failed => tr_of!("a candidate", "failed"),
            ProposalPlace::Declined => tr!("declined"),
            ProposalPlace::Withdrawn => tr!("taken back"),
        };
        let tone = match place {
            ProposalPlace::Waiting => "tag tag--warn",
            ProposalPlace::Approved if !is_approval_standing => "tag tag--warn",
            ProposalPlace::Approved | ProposalPlace::Publishing | ProposalPlace::Taken => {
                "tag tag--review"
            }
            ProposalPlace::Failed => "tag tag--bad",
            ProposalPlace::Published | ProposalPlace::Declined | ProposalPlace::Withdrawn => "tag",
        };
        Self { words, tone }
    }
}
