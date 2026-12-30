//! The items of a project in the order they are worked on.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::item::ItemState;

use super::store::StoreResult;
use crate::records::{QueueFilter, QueuePosition, QueuedItem};

/// The queue: the items by rank, then id.
#[async_trait]
pub trait QueueRows: Send {
    /// Every item of the project in queue order (by rank, then id), with its priority and status.
    async fn queue(&mut self, project: ProjectId) -> StoreResult<Vec<QueuedItem>>;
    /// Up to `limit` items matching `filter`, in queue order (by rank, then id), after the place
    /// `after` when one is given, each with its holds and the digests of its evidence.
    async fn items_in_queue(
        &mut self,
        project: ProjectId,
        filter: &QueueFilter,
        after: Option<&QueuePosition>,
        limit: usize,
    ) -> StoreResult<Vec<ItemState>>;
}
