//! Proposals of candidates as the routes answer them.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::use_cases::{DecidedProposal, ListedProposal, NamedProposal, ShownProposal};
use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::ids::{ProposalId, ThreadId};
use yw_domain::proposal::{
    CandidateDigest, Decided, DoneOutside, ProposalEnd, ProposalState, ProposalWords,
    ProposedCandidate, ProposedName, WhatItIsCalled,
};
use yw_domain::recipient::RecipientName;
use yw_domain::session::HostName;

/// What somebody did, and when.
#[derive(Debug, Serialize)]
struct DoneView {
    by: Handle,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
}

/// The process that leads a publication now.
#[derive(Debug, Serialize)]
struct LeaderView {
    by: Handle,
    host: HostName,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    since: OffsetDateTime,
}

/// Where a proposal stands.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum StateView {
    Waiting,
    Approved,
    Publishing,
    Closed,
}

/// A proposal in a list.
#[derive(Debug, Serialize)]
pub struct ProposalView {
    id: ProposalId,
    /// The whole id of the candidate.
    candidate: CandidateDigest,
    name: ProposedName,
    recipient: RecipientName,
    commit: CommitSha,
    /// How many changes it holds.
    changes: usize,
    by: Handle,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
    state: StateView,
    /// `null` while nobody approved it.
    approved: Option<DoneView>,
    /// The process that leads its publication; `null` when none does that is still heard of.
    led: Option<LeaderView>,
    /// Who closed it, or led the publication that did; `null` while it is open.
    closed: Option<DoneView>,
    /// How it closed; `null` while it is open.
    end: Option<ProposalEnd>,
}

impl ProposalView {
    /// The proposal as it stands at `now`.
    pub fn of(named: NamedProposal, now: OffsetDateTime) -> Self {
        let NamedProposal {
            proposal,
            by,
            approved_by,
            closed_by,
            led_by,
        } = named;
        let approval = proposal.approval();
        let approved = approved_by.zip(approval);
        let (state, closing) = match proposal.state {
            ProposalState::Waiting => (StateView::Waiting, None),
            ProposalState::Approved { .. } => (StateView::Approved, None),
            ProposalState::Publishing { .. } => (StateView::Publishing, None),
            ProposalState::Closed(closing) => (StateView::Closed, Some(closing)),
        };
        let hand = proposal.hand.filter(|held| held.is_live(now));
        let is_open = closing.is_none();
        Self {
            id: proposal.id,
            candidate: proposal.proposed.candidate,
            name: proposal.proposed.name,
            recipient: proposal.proposed.recipient,
            commit: proposal.proposed.commit,
            changes: proposal.proposed.changes.len(),
            by,
            at: proposal.at,
            state,
            approved: approved.map(|(by, approval)| DoneView {
                by,
                at: approval.at,
            }),
            led: led_by
                .zip(hand)
                .filter(|_| is_open)
                .map(|(by, held)| LeaderView {
                    by,
                    host: held.host,
                    since: held.since,
                }),
            closed: closed_by
                .zip(closing.as_ref())
                .map(|(by, closing)| DoneView { by, at: closing.at }),
            end: closing.map(|closing| closing.end),
        }
    }
}

/// One of the proposals of a project.
#[derive(Debug, Serialize)]
pub struct ListedView {
    #[serde(flatten)]
    proposal: ProposalView,
    /// When the publication ended because of which its own cannot begin any more; `null` when none did.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    overtaken_at: Option<OffsetDateTime>,
}

impl ListedView {
    /// The proposal as it stands at `now`.
    pub fn of(listed: ListedProposal, now: OffsetDateTime) -> Self {
        Self {
            proposal: ProposalView::of(listed.named, now),
            overtaken_at: listed.overtaken_at,
        }
    }
}

/// A publication that ended at the recipient of an open proposal after that was made.
#[derive(Debug, Serialize)]
struct OvertakenView {
    /// What the version is called that works there since; `null` when that is not known.
    version: Option<WhatItIsCalled>,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
}

/// A proposal with all that somebody who decides on it looks at.
#[derive(Debug, Serialize)]
pub struct ShownView {
    proposal: ProposalView,
    /// What is proposed.
    proposed: ProposedCandidate,
    /// By what the program that publishes tells a request made again from a new one.
    key: String,
    /// The conversation that tells of it; `null` when nobody else could be told. It may have been deleted.
    thread_id: Option<ThreadId>,
    /// Why the program refused last, when it did after the approval.
    refused: Option<ProposalWords>,
    /// `null` unless something may have been done outside.
    outside: Option<DoneOutside>,
    /// Whether the approval it has still counts.
    approval_stands: bool,
    /// `null` unless its publication cannot begin any more because of another one.
    overtaken: Option<OvertakenView>,
    /// Who may approve it; `null` when the project's settings name recipients and not this one.
    approvers: Option<Vec<Handle>>,
    /// The last version that worked at the recipient, before this one when this one was published.
    last_live: Option<ProposalView>,
    /// The publication that failed there after that.
    failed_since: Option<ProposalView>,
}

impl ShownView {
    /// The proposal as it stands at `now`.
    pub fn of(shown: ShownProposal, now: OffsetDateTime) -> Self {
        let ShownProposal {
            named,
            is_approval_standing,
            approvers,
            overtaken_by,
            choices: _,
            last_live,
            failed_since,
        } = shown;
        let brief = |one: Option<NamedProposal>| one.map(|one| ProposalView::of(one, now));
        let refused = match &named.proposal.state {
            ProposalState::Approved { refused, .. } => refused.clone(),
            ProposalState::Waiting
            | ProposalState::Publishing { .. }
            | ProposalState::Closed(_) => None,
        };
        Self {
            proposed: named.proposal.proposed.clone(),
            key: named.proposal.key(),
            thread_id: named.proposal.thread,
            refused,
            outside: named.proposal.done_outside(),
            approval_stands: is_approval_standing,
            overtaken: overtaken_by.map(|last| OvertakenView {
                version: last.version,
                at: last.at,
            }),
            approvers,
            last_live: brief(last_live),
            failed_since: brief(failed_since),
            proposal: ProposalView::of(named, now),
        }
    }
}

/// A proposal after something was decided on it.
#[derive(Debug, Serialize)]
pub struct DecidedView {
    #[serde(flatten)]
    shown: ShownView,
    /// Whether this call did it; `false` when that was so before.
    changed: bool,
}

impl DecidedView {
    /// The proposal as it stands at `now`.
    pub fn of(answer: DecidedProposal, now: OffsetDateTime) -> Self {
        Self {
            shown: ShownView::of(answer.shown, now),
            changed: match answer.decided {
                Decided::Now => true,
                Decided::Before => false,
            },
        }
    }
}
