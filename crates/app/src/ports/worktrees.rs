//! The rows the store keeps of the worktrees lent to members.

use async_trait::async_trait;
use yw_domain::ids::ProjectId;
use yw_domain::worktree::{PoolKey, WorktreePool};

use super::store::StoreResult;

/// The holds of the worktree pools of the project's members. A pool exists only through its holds:
/// one where nothing is held is not stored.
#[async_trait]
pub trait WorktreeRows: Send {
    /// The holds of one pool, ordered by worktree; an empty pool of that key when nothing is held.
    async fn worktree_pool(
        &mut self,
        project: ProjectId,
        key: &PoolKey,
    ) -> StoreResult<WorktreePool>;
    /// Every pool of the project with a hold, ordered by key, each with its holds ordered by
    /// worktree.
    async fn worktree_pools(&mut self, project: ProjectId) -> StoreResult<Vec<WorktreePool>>;
    /// Replaces every hold of the pool of `pool.key()` with the holds of `pool`; an empty pool
    /// removes them all.
    async fn put_worktree_pool(
        &mut self,
        project: ProjectId,
        pool: &WorktreePool,
    ) -> StoreResult<()>;
    /// Every pool with a hold, of every project that has not moved to another server, ordered by
    /// project and key.
    async fn busy_worktree_pools(&mut self) -> StoreResult<Vec<(ProjectId, PoolKey)>>;
}
