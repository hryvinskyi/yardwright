//! The rows the store keeps of what members said to managed runs.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::run::RunKey;
use yw_domain::run::words::KeptWords;

use super::store::StoreResult;

/// What was said last to each managed run of the project's members.
#[async_trait]
pub trait RunWordRows: Send {
    /// What was said last to a run that is kept.
    async fn run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<KeptWords>>;
    /// Keeps what was said to a run that is kept, in place of what was said before.
    async fn save_run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &KeptWords,
    ) -> StoreResult<()>;
    /// Deletes what was said to a run, if anything was.
    async fn delete_run_words(&mut self, project: ProjectId, run: &RunKey) -> StoreResult<()>;
}
