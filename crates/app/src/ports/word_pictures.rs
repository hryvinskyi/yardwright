//! The rows the store keeps of the pictures members add to what they say to managed runs.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::ProjectId;
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::run::words::WordPicture;

use super::store::StoreResult;

/// A picture kept for a run, without its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptWordPicture {
    /// What is told of it.
    pub picture: WordPicture,
    /// The key of the words it goes with; `None` while none name it.
    pub words: Option<SendingKey>,
    /// When it was added. Its key can name another picture once it is gone, added at another time.
    pub added_at: OffsetDateTime,
}

/// The pictures for the agents of the project's runs, one of a key for each run. Words come to have
/// theirs by [`RunWordRows::save_run_words`](super::RunWordRows::save_run_words), and what a run was
/// told goes with its steps
/// ([`RunRows::delete_old_run_steps`](super::RunRows::delete_old_run_steps)). Every picture counts
/// among the project's files ([`FileRows::files_size`](super::FileRows::files_size)).
#[async_trait]
pub trait WordPictureRows: Send {
    /// Keeps a picture for a run that is kept, with what it holds, added at `at` and named by no words
    /// yet; [`StoreError::Duplicate`](super::StoreError::Duplicate) when the run has one of this key.
    async fn insert_word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        picture: &WordPicture,
        at: OffsetDateTime,
        content: Vec<u8>,
    ) -> StoreResult<()>;
    /// The picture of a run under this key.
    async fn word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<Option<KeptWordPicture>>;
    /// What the picture of a run under this key holds.
    async fn word_picture_content(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<Option<Vec<u8>>>;
    /// How many pictures a run has, those that no words name among them.
    async fn count_word_pictures(&mut self, project: ProjectId, run: &RunKey)
    -> StoreResult<usize>;
    /// Deletes the picture of a run under this key, unless words name it. Answers whether it went.
    async fn delete_word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<bool>;
    /// Deletes the pictures of a run that the words under the key `words` name, whether or not those
    /// words are still kept.
    async fn delete_pictures_of_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &SendingKey,
    ) -> StoreResult<()>;
    /// Deletes at most `most` pictures of the project's runs that were added before `before` and that
    /// no words name, the oldest first. Answers how many.
    async fn delete_old_word_pictures(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
        most: u32,
    ) -> StoreResult<u64>;
}
