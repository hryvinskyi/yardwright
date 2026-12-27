//! The read of the items that are part of another.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::item::Subtask;

use super::store::StoreResult;

/// The tree the project's items make.
#[async_trait]
pub trait SubtaskRows: Send {
    /// Every item of the project that is part of another, in queue order (by rank, then id).
    async fn subtasks(&mut self, project: ProjectId) -> StoreResult<Vec<Subtask>>;
}
