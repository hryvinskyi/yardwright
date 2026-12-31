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

/// The class of the mark of one that somebody has to do something about.
const TO_LOOK_AT: &str = "tag tag--warn";
const UNDER_WAY: &str = "tag tag--review";

impl PlaceView {
    /// The mark of `proposal`, whose approval still counts when `is_approval_standing`, and whose publication
    /// cannot begin any more when it `is_overtaken` by another one.
    pub fn of(proposal: &Proposal, is_approval_standing: bool, is_overtaken: bool) -> Self {
        let (words, tone) = match proposal.stands().place {
            ProposalPlace::Waiting | ProposalPlace::Approved if is_overtaken => {
                (tr!("needs to be proposed anew"), TO_LOOK_AT)
            }
            ProposalPlace::Waiting => (tr!("waits for approval"), TO_LOOK_AT),
            ProposalPlace::Approved | ProposalPlace::Publishing | ProposalPlace::Taken
                if !is_approval_standing =>
            {
                (tr!("needs another approval"), TO_LOOK_AT)
            }
            ProposalPlace::Approved => (tr!("approved"), UNDER_WAY),
            ProposalPlace::Publishing => (tr!("being published"), UNDER_WAY),
            ProposalPlace::Taken => (tr!("accepted, not live yet"), UNDER_WAY),
            ProposalPlace::Published => (tr!("published"), "tag"),
            ProposalPlace::Failed => (tr_of!("a candidate", "failed"), "tag tag--bad"),
            ProposalPlace::Declined => (tr!("declined"), "tag"),
            ProposalPlace::Withdrawn => (tr!("taken back"), "tag"),
        };
        Self { words, tone }
    }
}
