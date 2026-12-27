//! The rows the store keeps of slots in use.

use async_trait::async_trait;
use yw_domain::ids::ProjectId;
use yw_domain::slot::SlotBoard;

use super::store::StoreResult;

/// The holds, waiters and offers of the project's slots.
#[async_trait]
pub trait SlotRows: Send {
    /// Every hold, waiter and offer, holds and offers ordered by slot, waiters by place.
    async fn slot_board(&mut self, project: ProjectId) -> StoreResult<SlotBoard>;
    /// Replaces every hold, waiter and offer of the project with these.
    async fn put_slot_board(&mut self, project: ProjectId, board: &SlotBoard) -> StoreResult<()>;
    /// Every project with a hold, a waiter or an offer, ordered by id, leaving out those that
    /// moved to another server.
    async fn busy_slot_projects(&mut self) -> StoreResult<Vec<ProjectId>>;
}
