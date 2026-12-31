//! The rows the store keeps of candidates put before those who may approve them.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId, ProposalId};
use yw_domain::proposal::{CandidateDigest, CandidateStart, Proposal};
use yw_domain::recipient::RecipientName;

use super::store::StoreResult;

/// Which proposals a list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalsListed {
    /// Those that can still come to something.
    Open,
    /// Those that closed, too.
    All,
}

/// How a publication came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicationEnd {
    /// The version works there.
    Published,
    /// It is not known to.
    Failed,
}

/// Proposals. A candidate has one open proposal at most, and a recipient one that is publishing; a write
/// that would make a second is refused as [`super::StoreError::Duplicate`].
#[async_trait]
pub trait ProposalRows: Send {
    /// Stores a new proposal.
    async fn insert_proposal(&mut self, project: ProjectId, proposal: &Proposal)
    -> StoreResult<()>;
    /// Writes where a stored proposal stands and which process leads it. What was proposed, by whom and
    /// when stays as it is stored.
    async fn update_proposal(&mut self, project: ProjectId, proposal: &Proposal)
    -> StoreResult<()>;
    /// The proposal of this number.
    async fn proposal(
        &mut self,
        project: ProjectId,
        id: ProposalId,
    ) -> StoreResult<Option<Proposal>>;
    /// The open proposal of this candidate.
    async fn open_proposal_of(
        &mut self,
        project: ProjectId,
        candidate: &CandidateDigest,
    ) -> StoreResult<Option<Proposal>>;
    /// The proposals of the candidates that begin in this way, the newest first.
    async fn proposals_starting_with(
        &mut self,
        project: ProjectId,
        start: &CandidateStart,
    ) -> StoreResult<Vec<Proposal>>;
    /// The open proposals for this recipient, by their numbers.
    async fn open_proposals_to(
        &mut self,
        project: ProjectId,
        recipient: &RecipientName,
    ) -> StoreResult<Vec<Proposal>>;
    /// The open proposals whose publication a process of the member leads or led last, by their numbers.
    async fn open_proposals_led_by(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<Proposal>>;
    /// The newest `most` proposals, the newest first.
    async fn proposals(
        &mut self,
        project: ProjectId,
        listed: ProposalsListed,
        most: u32,
    ) -> StoreResult<Vec<Proposal>>;
    /// The last proposal for this recipient that closed in this way, before `before` when that is given.
    async fn last_ended_at(
        &mut self,
        project: ProjectId,
        recipient: &RecipientName,
        end: PublicationEnd,
        before: Option<OffsetDateTime>,
    ) -> StoreResult<Option<Proposal>>;
    /// Deletes the proposals that closed before `closed_before`, but for the last one of each recipient that
    /// was published: it tells what works there. Answers how many went.
    async fn delete_old_proposals(
        &mut self,
        project: ProjectId,
        closed_before: OffsetDateTime,
    ) -> StoreResult<u64>;
}
