//! The rows the store keeps of what members said to managed runs.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::run::RunKey;
use yw_domain::run::words::KeptWords;

use super::store::StoreResult;

/// What was said last to each managed run of the project's members.
#[async_trait]
pub trait RunWordRows: Send {
    /// What was said last to a run that is kept, with its pictures.
    async fn run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<KeptWords>>;
    /// Keeps what was said to a run that is kept, in place of what was said before, and has it name its
    /// pictures. The caller must have read those in this transaction. The other pictures of the words
    /// said before stay as they are, since the agent may have them
    /// ([`WordPictureRows::delete_pictures_of_words`](super::WordPictureRows::delete_pictures_of_words)).
    async fn save_run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &KeptWords,
    ) -> StoreResult<()>;
    /// Deletes what was said last to a run, if anything was, with the pictures it names.
    async fn delete_run_words(&mut self, project: ProjectId, run: &RunKey) -> StoreResult<()>;
}
