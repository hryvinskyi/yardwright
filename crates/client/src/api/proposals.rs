//! Candidates that are proposed to those who may approve them, and the steps of their publication.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::ids::{ProposalId, ThreadId};
use yw_domain::proposal::{
    CandidateDigest, DoneOutside, Hand, ProposalEnd, ProposalWords, ProposedCandidate,
    ProposedName, PublicationFact, WayDigest, WhatItIsCalled,
};
use yw_domain::recipient::RecipientName;
use yw_domain::session::HostName;

/// What somebody did, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoneBy {
    /// Who.
    pub by: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The process that leads a publication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationLeader {
    /// Whose it is.
    pub by: Handle,
    /// On which machine it runs.
    pub host: HostName,
    /// Since when it leads.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
}

/// Where a proposal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStage {
    /// Nobody decided on it yet.
    Waiting,
    /// It is approved, and nothing is done outside.
    Approved,
    /// Something may have been done outside.
    Publishing,
    /// Nothing more becomes of it.
    Closed,
}

/// A proposal in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateProposal {
    /// Its number.
    pub id: ProposalId,
    /// The whole id of the candidate.
    pub candidate: CandidateDigest,
    /// What the project calls the scenario it was made by.
    pub name: ProposedName,
    /// Who gets it.
    pub recipient: RecipientName,
    /// The commit that holds all changes.
    pub commit: CommitSha,
    /// How many changes it holds.
    pub changes: usize,
    /// Who proposed it.
    pub by: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Where it stands.
    pub state: ProposalStage,
    /// Who approved it.
    pub approved: Option<DoneBy>,
    /// The process that leads its publication, when one does that is still heard of.
    pub led: Option<PublicationLeader>,
    /// Who closed it, or led the publication that did.
    pub closed: Option<DoneBy>,
    /// How it closed.
    pub end: Option<ProposalEnd>,
}

/// `GET /v1/proposals`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateProposals {
    /// The newest first.
    pub proposals: Vec<ListedProposal>,
}

/// One of the proposals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedProposal {
    /// The proposal.
    #[serde(flatten)]
    pub proposal: CandidateProposal,
    /// When the publication ended because of which its own cannot begin any more.
    #[serde(with = "time::serde::rfc3339::option")]
    pub overtaken_at: Option<OffsetDateTime>,
}

/// `GET /v1/proposals/live`: the last version that worked at a recipient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveVersion {
    /// What was proposed of it; `None` when the server knows of none.
    pub proposed: Option<ProposedCandidate>,
}

/// A publication that ended at the recipient of an open proposal after that was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overtaken {
    /// What the version is called that works there since; `None` when that is not known.
    pub version: Option<WhatItIsCalled>,
    /// When it ended.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// `GET /v1/candidates/{start}/proposal`: a proposal with all that somebody who decides on it looks at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownProposal {
    /// Where it stands.
    pub proposal: CandidateProposal,
    /// What is proposed.
    pub proposed: ProposedCandidate,
    /// By what the program that publishes tells a request made again from a new one.
    pub key: String,
    /// The conversation that tells of it.
    pub thread_id: Option<ThreadId>,
    /// Why the program refused last.
    pub refused: Option<ProposalWords>,
    /// What is known of what was done outside; `None` when nothing was.
    pub outside: Option<DoneOutside>,
    /// Whether the approval it has still counts.
    pub approval_stands: bool,
    /// The publication because of which its own cannot begin any more.
    pub overtaken: Option<Overtaken>,
    /// Who may approve it; `None` when the project's settings name recipients and not this one.
    pub approvers: Option<Vec<Handle>>,
    /// The last version that worked at the recipient, before this one when this one was published.
    pub last_live: Option<CandidateProposal>,
    /// The publication that failed there after that.
    pub failed_since: Option<CandidateProposal>,
}

/// A proposal after something was decided on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecidedProposal {
    /// As it is then.
    #[serde(flatten)]
    pub shown: ShownProposal,
    /// Whether this call did it, and it was not so before.
    pub changed: bool,
}

/// A process that leads a publication, or wants to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LeadRequest {
    /// What it calls itself.
    pub hand: Hand,
    /// The way in which it would publish.
    pub way: WayDigest,
}

/// `POST /v1/proposals/{id}/publication/record`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordFactRequest<'a> {
    /// What the process calls itself.
    pub hand: &'a Hand,
    /// What it found out.
    pub fact: &'a PublicationFact,
}

/// The answer to a fact that was recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactRecorded {
    /// The proposal as it is then.
    pub proposal: CandidateProposal,
}
