//! The rows the store keeps of grants, and of those members asked for.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::grant::{AskedGrant, GrantAsk, GrantBlock};
use yw_domain::ids::{GrantId, MemberId, MessageId, ProjectId};

use super::store::StoreResult;
use crate::records::{AskedGrantRecord, GrantRecord};

/// Grants.
#[async_trait]
pub trait GrantRows: Send {
    /// Every grant, ordered by id.
    async fn grants(&mut self, project: ProjectId) -> StoreResult<Vec<GrantRecord>>;
    /// The grant of this id.
    async fn grant(&mut self, project: ProjectId, id: GrantId) -> StoreResult<Option<GrantRecord>>;
    /// Stores a new grant.
    async fn insert_grant(&mut self, project: ProjectId, grant: &GrantRecord) -> StoreResult<()>;
    /// Removes a grant.
    async fn delete_grant(&mut self, project: ProjectId, id: GrantId) -> StoreResult<()>;
    /// Records a revoke that sticks. A block already recorded between the same two claims, members
    /// and area is kept as it is, with its first revoke time; recording it again is not an error.
    async fn insert_grant_block(
        &mut self,
        project: ProjectId,
        block: &GrantBlock,
    ) -> StoreResult<()>;
    /// Every revoke that sticks, ordered by asker, asker's item, when the asker claimed it, holder,
    /// holder's item, when the holder claimed it, and area as `repo:area`. Whether one still stands
    /// is the caller's to judge from the claims.
    async fn grant_blocks(&mut self, project: ProjectId) -> StoreResult<Vec<GrantBlock>>;
}

/// The grants members asked of the holders of areas.
#[async_trait]
pub trait AskedGrantRows: Send {
    /// Stores a request. A second one for the same message fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn insert_asked_grant(
        &mut self,
        project: ProjectId,
        asked: &AskedGrant,
    ) -> StoreResult<()>;
    /// Every unsettled request put to `holder` that they have not answered — they wrote no message
    /// in the conversation it started — ordered by message, each with whether yw left it to them;
    /// one left to them is listed as any other, since they still decide it. Whether one still
    /// waits for their decision is decided by the caller.
    async fn unanswered_asked_grants(
        &mut self,
        project: ProjectId,
        holder: MemberId,
    ) -> StoreResult<Vec<AskedGrantRecord>>;
    /// Every request of the project not settled yet, whether or not its holder answered, each with
    /// whether yw left it to its holder and when it was asked: the `created_at` of the message
    /// that asked. Ordered by message. yw decides on their holders' behalf those not left to
    /// them; one left to its holder is only settled once it closes.
    async fn unsettled_asked_grants(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(AskedGrantRecord, OffsetDateTime)>>;
    /// Leaves the request the message asked to its holder for good: yw never grants it on their
    /// behalf ([`AskedGrantRows::unsettled_asked_grants`] marks it), and it is still listed for the
    /// holder ([`AskedGrantRows::unanswered_asked_grants`]) until settled. Leaving one again changes
    /// nothing, and a message that asked none is left alone.
    async fn leave_asked_grant_to_holder(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<()>;
    /// Settles the request the message asked, at `at`, so that yw never decides it again. A
    /// request settled already keeps its first time, and a message that asked none is left alone.
    async fn settle_asked_grant(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Settles, at `at`, every unsettled request `asker` put to `holder` in `area` for `item`,
    /// leaving their requests for other items as they are.
    async fn settle_asked_grants_for_item(
        &mut self,
        project: ProjectId,
        asked: &GrantAsk,
        holder: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Settles, at `at`, every unsettled request `asker` put to `holder` in `area`, whatever the
    /// item it was asked for.
    async fn settle_asked_grants_between(
        &mut self,
        project: ProjectId,
        asker: MemberId,
        holder: MemberId,
        area: &QualifiedArea,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
}
