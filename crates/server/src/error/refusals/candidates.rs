//! How a refusal about a proposal of a candidate is answered, and what it names.

use axum::http::StatusCode;

use yw_app::{CandidateRefused, ProposalRefusal};
use yw_domain::proposal::{CandidateDigest, ProposalRefused};

use super::Details;

/// The HTTP status of a refused proposal, decision or step of a publication: what another member may do is
/// forbidden, what names nothing or too much, or lacks something, cannot be processed, and all else conflicts
/// with where the proposal and its recipient stand.
pub(super) const fn candidate_status(refused: &CandidateRefused) -> StatusCode {
    match refused {
        CandidateRefused::Proposal(refusal) => match &refusal.reason {
            ProposalRefused::NotAnApprover
            | ProposalRefused::OwnProposal
            | ProposalRefused::NotToWithdraw
            | ProposalRefused::NotAPublisher => StatusCode::FORBIDDEN,
            ProposalRefused::NoWords => StatusCode::UNPROCESSABLE_ENTITY,
            ProposalRefused::Differs { .. }
            | ProposalRefused::NotApproved
            | ProposalRefused::IsApproved { .. }
            | ProposalRefused::ApprovalLapsed { .. }
            | ProposalRefused::AnotherWay
            | ProposalRefused::RecipientMoved { .. }
            | ProposalRefused::Runs(_)
            | ProposalRefused::HandLost
            | ProposalRefused::StillAsked { .. }
            | ProposalRefused::WasTaken
            | ProposalRefused::HasBegun
            | ProposalRefused::HasGoneOn
            | ProposalRefused::IsClosed => StatusCode::CONFLICT,
        },
        CandidateRefused::NotAProposal(_)
        | CandidateRefused::UnknownRecipient(_)
        | CandidateRefused::WrittenOtherwise { .. }
        | CandidateRefused::Ambiguous { .. } => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// What it names.
pub(super) fn candidate_details(refused: &CandidateRefused, details: &mut Details) {
    match refused {
        CandidateRefused::Proposal(refusal) => proposal_details(refusal, details),
        CandidateRefused::NotAProposal(_) => {}
        CandidateRefused::UnknownRecipient(unknown) => {
            details.put("recipient", &unknown.name);
            details.put("recipients", &unknown.listed);
        }
        CandidateRefused::WrittenOtherwise { name, known } => {
            details.put("recipient", name);
            details.put("recipients", [known]);
        }
        CandidateRefused::Ambiguous { candidates, .. } => {
            let candidates: Vec<&str> = candidates.iter().map(CandidateDigest::as_str).collect();
            details.put("candidates", candidates);
        }
    }
}

fn proposal_details(refusal: &ProposalRefusal, details: &mut Details) {
    let ProposalRefusal {
        reason,
        member,
        candidate,
        may,
    } = refusal;
    if let Some(member) = member {
        details.put("member", member);
    }
    if let Some(candidate) = candidate {
        details.put("candidate", candidate);
    }
    if let Some(may) = may {
        details.put("may", may);
    }
    match reason {
        ProposalRefused::Differs { parts } => details.put("parts", parts),
        ProposalRefused::RecipientMoved { version, at } => {
            if let Some(version) = version {
                details.put("version", version);
            }
            details.time("at", *at);
        }
        ProposalRefused::Runs(running) => {
            if let Some(leader) = &running.led_by {
                details.put("host", &leader.host);
                details.time("since", leader.since);
            }
        }
        ProposalRefused::StillAsked { seconds_left } => details.put("seconds_left", seconds_left),
        ProposalRefused::NotAnApprover
        | ProposalRefused::OwnProposal
        | ProposalRefused::NotToWithdraw
        | ProposalRefused::NotAPublisher
        | ProposalRefused::NotApproved
        | ProposalRefused::IsApproved { .. }
        | ProposalRefused::ApprovalLapsed { .. }
        | ProposalRefused::AnotherWay
        | ProposalRefused::HandLost
        | ProposalRefused::WasTaken
        | ProposalRefused::HasBegun
        | ProposalRefused::HasGoneOn
        | ProposalRefused::NoWords
        | ProposalRefused::IsClosed => {}
    }
}
