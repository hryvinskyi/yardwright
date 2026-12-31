//! The files attached to items and to the notes on them.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{FileId, ItemId, MemberId, NoteId, ProjectId};
use yw_domain::item::{AttachedFile, SendingKey};

use super::store::StoreResult;

/// Files, each with its content. What a file holds and what it is called never change; a draft is put
/// on a note once.
#[async_trait]
pub trait FileRows: Send {
    /// Stores a file with its content, under the key of the sending that brought it;
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when its author sent another file of
    /// the project under that key.
    async fn insert_file(
        &mut self,
        project: ProjectId,
        file: &AttachedFile,
        key: &SendingKey,
        content: Vec<u8>,
    ) -> StoreResult<()>;
    /// The file of this id, whichever item it is on, a draft too.
    async fn file(&mut self, project: ProjectId, id: FileId) -> StoreResult<Option<AttachedFile>>;
    /// The file this member sent under a key.
    async fn file_by_key(
        &mut self,
        project: ProjectId,
        author: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<AttachedFile>>;
    /// What the file of this id holds.
    async fn file_content(
        &mut self,
        project: ProjectId,
        id: FileId,
    ) -> StoreResult<Option<Vec<u8>>>;
    /// Every file of an item and of its notes, in the order they were attached. A draft is left
    /// out.
    async fn files_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<AttachedFile>>;
    /// The files this member has waiting for a note of the item, in the order they were sent.
    async fn drafts_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
        author: MemberId,
    ) -> StoreResult<Vec<AttachedFile>>;
    /// How many bytes all files of the project hold: drafts among them, the pictures that are kept of
    /// its runs, those members added to what they say to its runs, and the files of its documents.
    async fn files_size(&mut self, project: ProjectId) -> StoreResult<u64>;
    /// Puts a draft on a note. The caller must have read the draft in this transaction.
    async fn put_on_note(
        &mut self,
        project: ProjectId,
        id: FileId,
        note: NoteId,
    ) -> StoreResult<()>;
    /// Deletes the file of this id with its content. Answers whether there was one.
    async fn delete_file(&mut self, project: ProjectId, id: FileId) -> StoreResult<bool>;
    /// Deletes at most `most` drafts sent before `before`, the oldest first. Answers how many.
    async fn delete_old_drafts(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
        most: u32,
    ) -> StoreResult<u64>;
}
