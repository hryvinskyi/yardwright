//! The rows the store keeps of what was put to the arbiters.

use async_trait::async_trait;
use yw_domain::ids::{ItemId, MessageId, ProjectId};

use super::store::StoreResult;
use crate::records::EscalationRecord;

/// The escalations members sent to the arbiters.
#[async_trait]
pub trait EscalationRows: Send {
    /// Stores an escalation. A second one for the same message fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn insert_escalation(
        &mut self,
        project: ProjectId,
        escalation: &EscalationRecord,
    ) -> StoreResult<()>;
    /// The escalations that still wait — none of the arbiters stored with each has acknowledged its
    /// message — newest first. A settled one is never read, so the cost follows what is open, not
    /// the history.
    async fn open_escalations(&mut self, project: ProjectId) -> StoreResult<Vec<EscalationRecord>>;
    /// Records that the pair of tied claims `tie`, by its two work items, the lower first, was put
    /// to the arbiters of the escalation whose message is `message`. A pair it already carries is
    /// kept once, and a message that stores no escalation changes nothing.
    async fn add_escalation_tie(
        &mut self,
        project: ProjectId,
        message: MessageId,
        tie: [ItemId; 2],
    ) -> StoreResult<()>;
}
