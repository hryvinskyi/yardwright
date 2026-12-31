//! Why nothing is done with a proposal of a candidate.

use std::fmt;

use thiserror::Error;

use yw_domain::handle::Handle;
use yw_domain::proposal::{
    CandidateDigest, CandidateStart, NotAProposal, ProposalRefused, Running,
};
use yw_domain::recipient::RecipientName;
use yw_domain::settings::UnknownRecipient;

use crate::utc_text::utc_minute;

/// Why a proposal is not made, or stays as it is.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CandidateRefused {
    /// Its own rules refuse it.
    #[error(transparent)]
    Proposal(#[from] ProposalRefusal),
    /// It holds too much, or not enough.
    #[error(transparent)]
    NotAProposal(#[from] NotAProposal),
    /// The project's settings do not name its recipient.
    #[error(transparent)]
    UnknownRecipient(#[from] UnknownRecipient),
    /// It is for a recipient that is in use, written in another way.
    #[error(
        "candidates of this project go to '{known}', and '{name}' is only another way to write that: write it \
         as '{known}', in the project's settings too"
    )]
    WrittenOtherwise {
        /// As it is written here.
        name: RecipientName,
        /// As it is written in the proposals before.
        known: RecipientName,
    },
    /// Several candidates begin in this way.
    #[error("several candidates begin with {start}: {}; say more of it", in_a_row(.candidates))]
    Ambiguous {
        /// The beginning.
        start: CandidateStart,
        /// Those that begin with it.
        candidates: Vec<CandidateDigest>,
    },
}

fn in_a_row(candidates: &[CandidateDigest]) -> String {
    let short: Vec<&str> = candidates.iter().map(CandidateDigest::short).collect();
    short.join(", ")
}

/// A refusal of the domain with the members and the candidate it is about.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub struct ProposalRefusal {
    /// Why.
    pub reason: ProposalRefused,
    /// The member the reason names, when it names one.
    pub member: Option<Handle>,
    /// The candidate whose publication is in the way, when the reason is one.
    pub candidate: Option<CandidateDigest>,
    /// Who may do it instead, when the reason is that whoever asked may not.
    pub may: Option<Vec<Handle>>,
}

impl fmt::Display for ProposalRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_reason(f)?;
        match self.may.as_deref() {
            None => Ok(()),
            Some([]) => f.write_str(
                "; nobody in the project may: an admin names somebody who can in the project's settings, \
                 under [[recipients]]",
            ),
            Some(may) => {
                let may: Vec<&str> = may.iter().map(Handle::as_str).collect();
                write!(f, "; who may: {}", may.join(", "))
            }
        }
    }
}

impl ProposalRefusal {
    fn write_reason(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.reason, &self.member) {
            (ProposalRefused::IsApproved { .. }, Some(by)) => {
                write!(f, "{by} approved it already: withdraw it to take that back")
            }
            (ProposalRefused::ApprovalLapsed { .. }, Some(by)) => write!(
                f,
                "{by} approved it and may not do that any more: somebody else has to approve it"
            ),
            (
                ProposalRefused::Runs(Running {
                    led_by: Some(leader),
                    ..
                }),
                Some(by),
            ) => {
                write!(f, "{by} publishes")?;
                if let Some(candidate) = &self.candidate {
                    write!(f, " candidate {}", candidate.short())?;
                }
                let since = utc_minute(leader.since);
                write!(f, " to this recipient, on {}, since {since}", leader.host)
            }
            (ProposalRefused::Runs(_), _) => match &self.candidate {
                Some(candidate) => write!(
                    f,
                    "candidate {} began to be published to this recipient, and its end is not known: go on \
                     with it, or let somebody who may approve it withdraw it",
                    candidate.short()
                ),
                None => write!(f, "{}", self.reason),
            },
            (
                ProposalRefused::Differs { .. }
                | ProposalRefused::NotAnApprover
                | ProposalRefused::OwnProposal
                | ProposalRefused::NotToWithdraw
                | ProposalRefused::NotAPublisher
                | ProposalRefused::NotApproved
                | ProposalRefused::IsApproved { .. }
                | ProposalRefused::ApprovalLapsed { .. }
                | ProposalRefused::AnotherWay
                | ProposalRefused::RecipientMoved { .. }
                | ProposalRefused::HandLost
                | ProposalRefused::StillAsked { .. }
                | ProposalRefused::WasTaken
                | ProposalRefused::HasBegun
                | ProposalRefused::HasGoneOn
                | ProposalRefused::NoWords
                | ProposalRefused::IsClosed,
                _,
            ) => write!(f, "{}", self.reason),
        }
    }
}

impl CandidateRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Proposal(refusal) => match &refusal.reason {
                ProposalRefused::Differs { .. } => "proposal_differs",
                ProposalRefused::NotAnApprover => "not_an_approver",
                ProposalRefused::OwnProposal => "own_proposal",
                ProposalRefused::NotToWithdraw => "not_to_withdraw",
                ProposalRefused::NotAPublisher => "not_a_publisher",
                ProposalRefused::NotApproved => "not_approved",
                ProposalRefused::IsApproved { .. } => "proposal_approved",
                ProposalRefused::ApprovalLapsed { .. } => "approval_lapsed",
                ProposalRefused::AnotherWay => "another_way_to_publish",
                ProposalRefused::RecipientMoved { .. } => "recipient_moved",
                ProposalRefused::Runs(_) => "publication_runs",
                ProposalRefused::HandLost => "publication_led_elsewhere",
                ProposalRefused::StillAsked { .. } => "publication_still_asked",
                ProposalRefused::WasTaken => "publication_taken",
                ProposalRefused::HasBegun => "publication_began",
                ProposalRefused::HasGoneOn => "publication_went_on",
                ProposalRefused::NoWords => "withdrawal_needs_words",
                ProposalRefused::IsClosed => "proposal_closed",
            },
            Self::NotAProposal(refused) => match refused {
                NotAProposal::NoChanges | NotAProposal::NoChecks => "proposal_incomplete",
                NotAProposal::TooManyChanges
                | NotAProposal::TooManyChecks
                | NotAProposal::TooManySettings
                | NotAProposal::TooMuchByHand
                | NotAProposal::TooMuchLeftOut => "proposal_too_large",
            },
            Self::UnknownRecipient(_) => "unknown_recipient",
            Self::WrittenOtherwise { .. } => "recipient_written_otherwise",
            Self::Ambiguous { .. } => "ambiguous_candidate",
        }
    }
}
