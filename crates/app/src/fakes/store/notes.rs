//! The notes on items and their reactions, of the in-memory store.

use async_trait::async_trait;

use yw_domain::ids::{ItemId, MemberId, NoteId, ProjectId};
use yw_domain::item::Note;

use super::MemoryTx;
use crate::ports::{NoteRows, StoreError, StoreResult};
use crate::records::{GivenReaction, SourceKey, StoredNote};

impl MemoryTx {
    fn stored_note(&mut self, project: ProjectId, id: NoteId) -> StoreResult<&mut StoredNote> {
        self.work
            .notes
            .iter_mut()
            .find(|(p, stored)| *p == project && stored.note.id == id)
            .map(|(_, stored)| stored)
            .ok_or_else(|| StoreError::Corrupt {
                what: format!("there is no note {id} to change"),
            })
    }
}

/// Whether the two are the same reaction of one member to one note, whenever each was given.
fn is_same(one: &GivenReaction, other: &GivenReaction) -> bool {
    (one.note, one.by, one.reaction) == (other.note, other.by, other.reaction)
}

#[async_trait]
impl NoteRows for MemoryTx {
    async fn insert_note(
        &mut self,
        project: ProjectId,
        note: &Note,
        key: Option<&SourceKey>,
    ) -> StoreResult<()> {
        let taken = self.work.notes.iter().any(|(p, stored)| {
            *p == project
                && (stored.note.id == note.id
                    || (key.is_some() && stored.source_key.as_ref() == key))
        });
        if taken {
            return Err(StoreError::Duplicate);
        }
        let stored = StoredNote {
            note: note.clone(),
            source_key: key.cloned(),
        };
        self.work.notes.push((project, stored));
        Ok(())
    }

    async fn note(&mut self, project: ProjectId, id: NoteId) -> StoreResult<Option<StoredNote>> {
        Ok(self
            .work
            .notes
            .iter()
            .find(|(p, stored)| *p == project && stored.note.id == id)
            .map(|(_, stored)| stored.clone()))
    }

    async fn save_note(&mut self, project: ProjectId, note: &Note) -> StoreResult<()> {
        let stored = self.stored_note(project, note.id)?;
        stored.note.text = note.text.clone();
        stored.note.edited_at = note.edited_at;
        Ok(())
    }

    async fn delete_note(&mut self, project: ProjectId, id: NoteId) -> StoreResult<()> {
        self.stored_note(project, id)?;
        self.delete_files_on(project, id);
        let work = &mut self.work;
        work.reactions
            .retain(|(p, given)| *p != project || given.note != id);
        work.notes
            .retain(|(p, stored)| *p != project || stored.note.id != id);
        Ok(())
    }

    async fn note_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<Note>> {
        Ok(self
            .work
            .notes
            .iter()
            .find(|(p, stored)| *p == project && stored.source_key.as_ref() == Some(key))
            .map(|(_, stored)| stored.note.clone()))
    }

    async fn private_notes_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<StoredNote>> {
        let mut notes: Vec<_> = self
            .work
            .notes
            .iter()
            .filter(|(p, StoredNote { note, .. })| {
                *p == project
                    && note.item == item
                    && note.by == member
                    && !note.publish
                    && note.tracker_author.is_none()
            })
            .map(|(_, stored)| stored.clone())
            .collect();
        notes.sort_by_key(|stored| stored.note.id);
        Ok(notes)
    }

    async fn bind_note_source_key(
        &mut self,
        project: ProjectId,
        note: NoteId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        if self.note_by_source_key(project, key).await?.is_some() {
            return Err(StoreError::Duplicate);
        }
        let stored = self.stored_note(project, note)?;
        if stored.source_key.is_some() {
            return Err(StoreError::Corrupt {
                what: "the unkeyed note could not be found".to_owned(),
            });
        }
        stored.source_key = Some(key.clone());
        Ok(())
    }

    async fn notes_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<StoredNote>> {
        let mut notes: Vec<StoredNote> = self
            .work
            .notes
            .iter()
            .filter(|(p, stored)| *p == project && stored.note.item == item)
            .map(|(_, stored)| stored.clone())
            .collect();
        notes.sort_by_key(|stored| std::cmp::Reverse((stored.note.at, stored.note.id)));
        Ok(notes)
    }

    async fn react(&mut self, project: ProjectId, given: &GivenReaction) -> StoreResult<bool> {
        let known = |(p, one): &(ProjectId, GivenReaction)| *p == project && is_same(one, given);
        if self.work.reactions.iter().any(known) {
            return Ok(false);
        }
        self.work.reactions.push((project, *given));
        Ok(true)
    }

    async fn take_reaction_back(
        &mut self,
        project: ProjectId,
        given: &GivenReaction,
    ) -> StoreResult<bool> {
        let before = self.work.reactions.len();
        self.work
            .reactions
            .retain(|(p, one)| *p != project || !is_same(one, given));
        Ok(self.work.reactions.len() < before)
    }

    async fn reactions_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenReaction>> {
        let notes = self.notes_of(project, item).await?;
        let mut found: Vec<GivenReaction> = self
            .work
            .reactions
            .iter()
            .filter(|(p, given)| {
                *p == project && notes.iter().any(|stored| stored.note.id == given.note)
            })
            .map(|(_, given)| *given)
            .collect();
        found.sort_by_key(|given| given.at);
        Ok(found)
    }
}
