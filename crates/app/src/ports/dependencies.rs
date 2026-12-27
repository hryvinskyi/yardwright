//! The rows the store keeps of which work item is blocked by which.

use async_trait::async_trait;
use yw_domain::dependency::Dependency;
use yw_domain::ids::{ItemId, ProjectId};

use super::store::StoreResult;

/// The project's work graph: which item is blocked by which.
#[async_trait]
pub trait DependencyRows: Send {
    /// Every edge, ordered by item and then by blocker.
    async fn dependencies(&mut self, project: ProjectId) -> StoreResult<Vec<Dependency>>;
    /// Stores an edge, replacing the one of the same pair (and so its source).
    async fn save_dependency(&mut self, project: ProjectId, edge: &Dependency) -> StoreResult<()>;
    /// Removes the edge of this pair, if there is one.
    async fn delete_dependency(
        &mut self,
        project: ProjectId,
        item: ItemId,
        blocked_by: ItemId,
    ) -> StoreResult<()>;
}
