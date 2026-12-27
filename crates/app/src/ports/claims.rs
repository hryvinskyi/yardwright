//! The rows the store keeps of claims and of the paths shared under them.

use async_trait::async_trait;
use yw_domain::claim::Claim;
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::reservation::SharedPath;

use super::store::StoreResult;

/// Claims and the paths recorded as shared under them.
#[async_trait]
pub trait ClaimRows: Send {
    /// The item's claim, live or stale.
    async fn claim(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Option<Claim>>;
    /// Every claim, live and stale, ordered by item.
    async fn claims(&mut self, project: ProjectId) -> StoreResult<Vec<Claim>>;
    /// Stores the claim, replacing the item's previous one, with the areas it waits for. A claim
    /// waiting for an area another claim of the project waits for fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn save_claim(&mut self, project: ProjectId, claim: &Claim) -> StoreResult<()>;
    /// Removes the item's claim, with the areas it waits for.
    async fn delete_claim(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
    /// Every project with a claim that waits for an area, ordered by id, leaving out those that
    /// moved to another server.
    async fn pending_projects(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Every path recorded as shared, ordered by claim and path.
    async fn shared_paths(&mut self, project: ProjectId) -> StoreResult<Vec<SharedPath>>;
    /// Records a path as shared under a claim; recording it twice keeps one record.
    async fn insert_shared_path(
        &mut self,
        project: ProjectId,
        shared: &SharedPath,
    ) -> StoreResult<()>;
    /// Removes every path recorded under the item's claim.
    async fn delete_shared_paths(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
}
