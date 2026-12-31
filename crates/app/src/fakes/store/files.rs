//! The files attached to items and to their notes, of the in-memory store.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{FileId, ItemId, MemberId, NoteId, ProjectId};
use yw_domain::item::{AttachedFile, FilePlace, SendingKey};

use super::MemoryTx;
use crate::ports::{FileRows, StoreError, StoreResult};

/// A file with the key it was sent under and what it holds.
#[derive(Debug, Clone)]
pub(super) struct StoredFile {
    pub(super) file: AttachedFile,
    key: SendingKey,
    content: Vec<u8>,
}

impl MemoryTx {
    fn files_where(
        &self,
        project: ProjectId,
        wanted: impl Fn(&AttachedFile) -> bool,
    ) -> Vec<AttachedFile> {
        let mut found: Vec<AttachedFile> = self
            .work
            .files
            .iter()
            .filter(|(p, stored)| *p == project && wanted(&stored.file))
            .map(|(_, stored)| stored.file.clone())
            .collect();
        found.sort_by_key(|file| (file.at, file.id));
        found
    }

    fn delete_files(&mut self, project: ProjectId, gone: impl Fn(&AttachedFile) -> bool) -> usize {
        let before = self.work.files.len();
        self.work
            .files
            .retain(|(p, stored)| *p != project || !gone(&stored.file));
        before - self.work.files.len()
    }

    /// Deletes the files on a note, with their content.
    pub(super) fn delete_files_on(&mut self, project: ProjectId, note: NoteId) {
        self.delete_files(project, |file| file.place == FilePlace::Note(note));
    }
}

#[async_trait]
impl FileRows for MemoryTx {
    async fn insert_file(
        &mut self,
        project: ProjectId,
        file: &AttachedFile,
        key: &SendingKey,
        content: Vec<u8>,
    ) -> StoreResult<()> {
        let taken = self.work.files.iter().any(|(p, stored)| {
            *p == project
                && (stored.file.id == file.id || (stored.file.by == file.by && stored.key == *key))
        });
        if taken {
            return Err(StoreError::Duplicate);
        }
        let stored = StoredFile {
            file: file.clone(),
            key: key.clone(),
            content,
        };
        self.work.files.push((project, stored));
        Ok(())
    }

    async fn file(&mut self, project: ProjectId, id: FileId) -> StoreResult<Option<AttachedFile>> {
        Ok(self.files_where(project, |file| file.id == id).pop())
    }

    async fn file_by_key(
        &mut self,
        project: ProjectId,
        author: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<AttachedFile>> {
        Ok(self
            .work
            .files
            .iter()
            .find(|(p, stored)| *p == project && stored.file.by == author && stored.key == *key)
            .map(|(_, stored)| stored.file.clone()))
    }

    async fn file_content(
        &mut self,
        project: ProjectId,
        id: FileId,
    ) -> StoreResult<Option<Vec<u8>>> {
        Ok(self
            .work
            .files
            .iter()
            .find(|(p, stored)| *p == project && stored.file.id == id)
            .map(|(_, stored)| stored.content.clone()))
    }

    async fn files_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<AttachedFile>> {
        Ok(self.files_where(project, |file| {
            file.item == item && file.place != FilePlace::Draft
        }))
    }

    async fn drafts_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
        author: MemberId,
    ) -> StoreResult<Vec<AttachedFile>> {
        Ok(self.files_where(project, |file| {
            file.item == item && file.by == author && file.place == FilePlace::Draft
        }))
    }

    async fn files_size(&mut self, project: ProjectId) -> StoreResult<u64> {
        let files = self.files_where(project, |_| true);
        let attached: u64 = files.iter().map(|file| file.size).sum();
        let runs = &self.work.runs;
        let shown = runs.pictures.size(project) + runs.word_pictures.size(project);
        Ok(attached + shown + self.work.documents.files_size(project))
    }

    async fn put_on_note(
        &mut self,
        project: ProjectId,
        id: FileId,
        note: NoteId,
    ) -> StoreResult<()> {
        let stored = self
            .work
            .files
            .iter_mut()
            .find(|(p, stored)| {
                *p == project && stored.file.id == id && stored.file.place == FilePlace::Draft
            })
            .ok_or_else(|| StoreError::Corrupt {
                what: "the draft to put on a note could not be found".to_owned(),
            })?;
        stored.1.file.place = FilePlace::Note(note);
        Ok(())
    }

    async fn delete_file(&mut self, project: ProjectId, id: FileId) -> StoreResult<bool> {
        Ok(self.delete_files(project, |file| file.id == id) == 1)
    }

    async fn delete_old_drafts(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
        most: u32,
    ) -> StoreResult<u64> {
        let old: Vec<FileId> = self
            .files_where(project, |file| {
                file.place == FilePlace::Draft && file.at < before
            })
            .iter()
            .take(usize::try_from(most).unwrap_or(usize::MAX))
            .map(|file| file.id)
            .collect();
        self.delete_files(project, |file| old.contains(&file.id));
        Ok(old.len() as u64)
    }
}
