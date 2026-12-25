//! The notes written on items, and the reactions given to them.

use async_trait::async_trait;

use yw_domain::ids::{ItemId, MemberId, NoteId, ProjectId};
use yw_domain::item::Note;

use super::store::StoreResult;
use crate::records::{GivenReaction, SourceKey, StoredNote};

/// Notes and their reactions. An item never holds a note it does not name, and a reaction is always
/// of a note the project has.
#[async_trait]
pub trait NoteRows: Send {
    /// Stores a note, with the source key of the write that made it when it has one;
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when another note of the project has
    /// that key.
    async fn insert_note(
        &mut self,
        project: ProjectId,
        note: &Note,
        key: Option<&SourceKey>,
    ) -> StoreResult<()>;
    /// The note of this id, whichever item it is on.
    async fn note(&mut self, project: ProjectId, id: NoteId) -> StoreResult<Option<StoredNote>>;
    /// Stores what the note says now, and when its author changed it, over the stored note of its
    /// id. Nothing else of a note ever changes.
    async fn save_note(&mut self, project: ProjectId, note: &Note) -> StoreResult<()>;
    /// Deletes the note of this id with every reaction to it and every file on it.
    async fn delete_note(&mut self, project: ProjectId, id: NoteId) -> StoreResult<()>;
    /// The note stored under a source key.
    async fn note_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<Note>>;
    /// Unpublished notes written by this member on this item, in the order they were written.
    async fn private_notes_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<StoredNote>>;
    /// Gives an unkeyed note its source key. The caller must select it in this transaction.
    async fn bind_note_source_key(
        &mut self,
        project: ProjectId,
        note: NoteId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// Every note of an item, newest first.
    async fn notes_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<StoredNote>>;
    /// Stores a reaction unless its member gave the note the same one before. Answers whether it was
    /// stored.
    async fn react(&mut self, project: ProjectId, given: &GivenReaction) -> StoreResult<bool>;
    /// Deletes a reaction, whenever it was given. Answers whether there was one.
    async fn take_reaction_back(
        &mut self,
        project: ProjectId,
        given: &GivenReaction,
    ) -> StoreResult<bool>;
    /// Every reaction to the notes of an item, in the order they were given.
    async fn reactions_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenReaction>>;
}
