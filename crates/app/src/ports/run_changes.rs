//! The rows the store keeps of what managed runs changed.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::run::RunKey;
use yw_domain::run::changes::RunChanges;

use super::store::StoreResult;

/// What each managed run of the project's members changed.
#[async_trait]
pub trait RunChangeRows: Send {
    /// What a run changed, as its machine last told it.
    async fn run_changes(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<RunChanges>>;
    /// Keeps what a run that is kept changed, in place of what was told before.
    async fn save_run_changes(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        changes: &RunChanges,
    ) -> StoreResult<()>;
}
