//! The documents of the in-memory store, with their versions and their conflicts.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use async_trait::async_trait;

use yw_domain::document::{
    ConflictState, ContentDigest, Document, DocumentConflict, DocumentKind, DocumentPath,
    DocumentVersion, Editions, FormerPath, NameKey, PathKey,
};
use yw_domain::ids::{ConflictId, DocumentId, MemberId, ProjectId, VersionId};
use yw_domain::item::SendingKey;

use super::{MemoryStore, MemoryTx};
use crate::ports::{
    DocumentConflictRows, DocumentRows, DocumentVersionRows, HistoryPacking, StoreError,
    StoreResult,
};
use crate::records::{
    ConflictFilter, DocumentFilter, DocumentSending, DocumentsWithPaths, ListedDocument,
    VersionContent,
};

/// Every record of the documents, by its project first.
#[derive(Debug, Clone, Default)]
pub(super) struct DocumentsState {
    documents: BTreeMap<(ProjectId, DocumentId), Document>,
    former: BTreeMap<(ProjectId, DocumentId, PathKey), FormerPath>,
    /// Whose link it is, whose path it names, and that path.
    links_left: BTreeSet<(ProjectId, DocumentId, DocumentId, PathKey)>,
    versions: BTreeMap<(ProjectId, VersionId), StoredVersion>,
    files: BTreeMap<(ProjectId, ContentDigest), Arc<[u8]>>,
    conflicts: BTreeMap<(ProjectId, ConflictId), DocumentConflict>,
    sendings: BTreeMap<(ProjectId, MemberId, SendingKey), DocumentSending>,
}

#[derive(Debug, Clone)]
struct StoredVersion {
    version: DocumentVersion,
    text: Option<Arc<str>>,
}

impl DocumentsState {
    /// How many bytes the files of the documents take.
    pub(super) fn files_size(&self, project: ProjectId) -> u64 {
        let files = self.files.iter().filter(|((of, _), _)| *of == project);
        files.map(|(_, content)| content.len() as u64).sum()
    }

    pub(super) fn has_document(&self, project: ProjectId, id: DocumentId) -> bool {
        self.documents.contains_key(&(project, id))
    }

    pub(super) fn has_version(&self, project: ProjectId, id: VersionId) -> bool {
        self.versions.contains_key(&(project, id))
    }

    /// The first kind of record that refers to something that is not there.
    pub(super) fn dangling(
        &self,
        has_project: impl Fn(&ProjectId) -> bool,
        has_member: impl Fn(ProjectId, MemberId) -> bool,
    ) -> Option<&'static str> {
        let document = |of: &ProjectId, id: &DocumentId| self.has_document(*of, *id);
        let version = |of: &ProjectId, id: &VersionId| self.has_version(*of, *id);
        let checks = [
            (
                "a document",
                self.documents.keys().all(|(of, _)| has_project(of)),
            ),
            (
                "a path that a document has left",
                self.former
                    .iter()
                    .all(|((of, id, _), path)| document(of, id) && has_member(*of, path.moved_by)),
            ),
            (
                "a link that could not be rewritten",
                (self.links_left.iter())
                    .all(|(of, within, to, _)| document(of, within) && document(of, to)),
            ),
            (
                "a version of a document",
                (self.versions.iter()).all(|((of, _), kept)| document(of, &kept.version.document)),
            ),
            (
                "a conflict of a document",
                self.conflicts.iter().all(|((of, _), conflict)| {
                    let settled_by = match conflict.state {
                        ConflictState::Open(_) => None,
                        ConflictState::Settled { by, .. } => Some(by),
                    };
                    document(of, &conflict.document)
                        && version(of, &conflict.from)
                        && version(of, &conflict.against)
                        && settled_by.is_none_or(|by| has_member(*of, by))
                }),
            ),
            (
                "what was sent to a document",
                self.sendings.iter().all(|((of, by, _), sent)| {
                    has_member(*of, *by)
                        && document(of, &sent.document)
                        && version(of, &sent.version)
                }),
            ),
        ];
        let broken = checks.into_iter().find(|(_, holds)| !holds);
        broken.map(|(what, _)| what)
    }

    fn documents_of(&self, project: ProjectId) -> impl Iterator<Item = &Document> {
        let all = self.documents.iter();
        all.filter(move |((of, _), _)| *of == project)
            .map(|(_, document)| document)
    }

    fn former_of(&self, project: ProjectId) -> impl Iterator<Item = &FormerPath> {
        let all = self.former.iter();
        all.filter(move |((of, _, _), _)| *of == project)
            .map(|(_, path)| path)
    }

    /// The versions of a document, the latest last.
    fn versions_of(
        &self,
        project: ProjectId,
        document: DocumentId,
    ) -> impl DoubleEndedIterator<Item = &StoredVersion> {
        let all = self.versions.iter();
        all.filter(move |((of, _), kept)| *of == project && kept.version.document == document)
            .map(|(_, kept)| kept)
    }

    fn is_path_taken(&self, project: ProjectId, document: &Document) -> bool {
        let key = document.path.key();
        document.removed_at.is_none()
            && self.documents_of(project).any(|other| {
                other.id != document.id && other.removed_at.is_none() && other.path.key() == key
            })
    }

    fn is_file_held(&self, project: ProjectId, digest: &ContentDigest) -> bool {
        let mut versions = self.versions.iter();
        let mut conflicts = self.conflicts.iter();
        versions
            .any(|((of, _), kept)| *of == project && kept.version.content.as_ref() == Some(digest))
            || conflicts
                .any(|((of, _), conflict)| *of == project && file_of(conflict) == Some(digest))
    }
}

/// The file that an open conflict holds.
fn file_of(conflict: &DocumentConflict) -> Option<&ContentDigest> {
    match &conflict.state {
        ConflictState::Open(Editions::File { other }) => Some(other),
        ConflictState::Open(Editions::Text { .. } | Editions::Removed { .. })
        | ConflictState::Settled { .. } => None,
    }
}

pub(super) fn most_of<T>(found: impl Iterator<Item = T>, most: u32) -> Vec<T> {
    found
        .take(usize::try_from(most).unwrap_or(usize::MAX))
        .collect()
}

/// Stores a record under a key that has none; one that is there stays.
pub(super) fn insert_new<K: Ord, V>(
    records: &mut BTreeMap<K, V>,
    key: K,
    record: V,
) -> StoreResult<()> {
    match records.entry(key) {
        Entry::Occupied(_) => Err(StoreError::Duplicate),
        Entry::Vacant(free) => {
            free.insert(record);
            Ok(())
        }
    }
}

pub(super) fn unknown(what: &str) -> StoreError {
    StoreError::Corrupt {
        what: format!("{what} is not stored"),
    }
}

#[async_trait]
impl DocumentRows for MemoryTx {
    async fn insert_document(
        &mut self,
        project: ProjectId,
        document: &Document,
    ) -> StoreResult<()> {
        let kept = &mut self.work.documents;
        let key = (project, document.id);
        if kept.documents.contains_key(&key) || kept.is_path_taken(project, document) {
            return Err(StoreError::Duplicate);
        }
        kept.documents.insert(key, document.clone());
        Ok(())
    }

    async fn update_document(
        &mut self,
        project: ProjectId,
        document: &Document,
    ) -> StoreResult<()> {
        let kept = &mut self.work.documents;
        if kept.is_path_taken(project, document) {
            return Err(StoreError::Duplicate);
        }
        let stored = kept.documents.get_mut(&(project, document.id));
        *stored.ok_or_else(|| unknown("the document to change"))? = document.clone();
        Ok(())
    }

    async fn document(
        &mut self,
        project: ProjectId,
        id: DocumentId,
    ) -> StoreResult<Option<Document>> {
        Ok(self.work.documents.documents.get(&(project, id)).cloned())
    }

    async fn documents_named(
        &mut self,
        project: ProjectId,
        names: &BTreeSet<NameKey>,
    ) -> StoreResult<DocumentsWithPaths> {
        let kept = &self.work.documents;
        let is_named = |path: &DocumentPath| names.contains(&path.name_key());
        let there = kept
            .documents_of(project)
            .filter(|one| is_named(&one.path))
            .map(|one| one.id);
        let once = kept
            .former_of(project)
            .filter(|one| is_named(&one.path))
            .map(|one| one.document);
        let found: BTreeSet<DocumentId> = there.chain(once).collect();
        Ok(DocumentsWithPaths {
            documents: (kept.documents_of(project))
                .filter(|one| found.contains(&one.id))
                .cloned()
                .collect(),
            former: (kept.former_of(project))
                .filter(|one| found.contains(&one.document))
                .cloned()
                .collect(),
        })
    }

    async fn documents(
        &mut self,
        project: ProjectId,
        filter: &DocumentFilter,
        after: Option<DocumentId>,
        most: u32,
    ) -> StoreResult<Vec<ListedDocument>> {
        let kept = &self.work.documents;
        let folder = filter.folder.as_ref();
        let folder = folder.map(|folder| format!("{}/", folder.key().as_str()));
        let meant = kept.documents_of(project).filter(|one| {
            let is_in = |folder: &String| one.path.key().as_str().starts_with(folder);
            after.is_none_or(|after| one.id > after)
                && one.removed_at.is_some() == filter.removed
                && folder.as_ref().is_none_or(is_in)
        });
        let listed = meant.filter_map(|one| {
            let head = kept.versions.get(&(project, one.head))?;
            Some(ListedDocument {
                document: one.clone(),
                head: head.version.clone(),
            })
        });
        Ok(most_of(listed, most))
    }

    async fn document_count(&mut self, project: ProjectId) -> StoreResult<u64> {
        let all = self.work.documents.documents_of(project);
        Ok(all.filter(|one| one.removed_at.is_none()).count() as u64)
    }

    async fn notes_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
        most: u32,
    ) -> StoreResult<Vec<Document>> {
        let all = self.work.documents.documents_of(project);
        let mut found: Vec<Document> = all
            .filter(|one| one.removed_at.is_none() && one.head > version)
            .filter(|one| one.path.kind() == DocumentKind::Note)
            .cloned()
            .collect();
        found.sort_by_key(|one| one.head);
        Ok(most_of(found.into_iter(), most))
    }

    async fn documents_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
        most: u32,
    ) -> StoreResult<Vec<Document>> {
        let all = self.work.documents.documents_of(project);
        let mut found: Vec<Document> = all.filter(|one| one.head > version).cloned().collect();
        found.sort_by_key(|one| one.head);
        Ok(most_of(found.into_iter(), most))
    }

    async fn note_count_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
    ) -> StoreResult<u64> {
        Ok(self.notes_after(project, version, u32::MAX).await?.len() as u64)
    }

    async fn note_count_beyond(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        version: VersionId,
    ) -> StoreResult<u64> {
        let all = self.notes_after(project, VersionId(0), u32::MAX).await?;
        let beyond = all
            .iter()
            .filter(|one| one.id > document || one.head > version);
        Ok(beyond.count() as u64)
    }

    async fn put_former_path(&mut self, project: ProjectId, path: &FormerPath) -> StoreResult<()> {
        let key = (project, path.document, path.path.key());
        self.work.documents.former.insert(key, path.clone());
        Ok(())
    }

    async fn delete_former_path(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<()> {
        let key = (project, document, path.key());
        self.work.documents.former.remove(&key);
        Ok(())
    }

    async fn rewriting_paths(&mut self, project: ProjectId) -> StoreResult<Vec<FormerPath>> {
        let all = self.work.documents.former_of(project);
        let mut found: Vec<FormerPath> = all.filter(|path| path.is_rewriting).cloned().collect();
        found.sort_by_key(|path| (path.through, path.document, path.path.key()));
        Ok(found)
    }

    async fn rewriting_projects(&mut self) -> StoreResult<Vec<ProjectId>> {
        let all = self.work.documents.former.iter();
        let projects: BTreeSet<ProjectId> = all
            .filter(|((of, _, _), path)| path.is_rewriting && !self.work.is_closed(*of))
            .map(|((of, _, _), _)| *of)
            .collect();
        Ok(projects.into_iter().collect())
    }

    async fn put_link_left(
        &mut self,
        project: ProjectId,
        within: DocumentId,
        leads_to: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<()> {
        let link = (project, within, leads_to, path.key());
        self.work.documents.links_left.insert(link);
        Ok(())
    }

    async fn delete_links_left(
        &mut self,
        project: ProjectId,
        within: DocumentId,
    ) -> StoreResult<()> {
        let links = &mut self.work.documents.links_left;
        links.retain(|(of, one, _, _)| (*of, *one) != (project, within));
        Ok(())
    }

    async fn links_left(
        &mut self,
        project: ProjectId,
        leads_to: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<Vec<DocumentId>> {
        let key = path.key();
        let links = self.work.documents.links_left.iter();
        Ok(links
            .filter(|(of, _, to, named)| (*of, *to) == (project, leads_to) && *named == key)
            .map(|(_, within, _, _)| *within)
            .collect())
    }
}

#[async_trait]
impl DocumentVersionRows for MemoryTx {
    async fn last_version(&mut self, project: ProjectId) -> StoreResult<Option<VersionId>> {
        let all = self.work.documents.versions.keys();
        Ok(all
            .filter(|(of, _)| *of == project)
            .map(|(_, id)| *id)
            .max())
    }

    async fn insert_version(
        &mut self,
        project: ProjectId,
        version: &DocumentVersion,
        content: VersionContent,
    ) -> StoreResult<()> {
        let kept = &mut self.work.documents;
        let last = kept.versions_of(project, version.document).next_back();
        if version.previous != last.map(|last| last.version.id) {
            return Err(StoreError::Duplicate);
        }
        let text = match content {
            VersionContent::Text(text) => Some(Arc::from(text)),
            VersionContent::AsBefore => {
                let last = last.ok_or_else(|| unknown("the version before the first one"))?;
                last.text.clone()
            }
            VersionContent::File(file) => {
                if let Some(digest) = version.content.clone() {
                    kept.files
                        .entry((project, digest))
                        .or_insert_with(|| Arc::from(file));
                }
                None
            }
        };
        let key = (project, version.id);
        let version = version.clone();
        insert_new(&mut kept.versions, key, StoredVersion { version, text })
    }

    async fn version(
        &mut self,
        project: ProjectId,
        id: VersionId,
    ) -> StoreResult<Option<DocumentVersion>> {
        let kept = self.work.documents.versions.get(&(project, id));
        Ok(kept.map(|kept| kept.version.clone()))
    }

    async fn versions_of(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        before: Option<VersionId>,
        most: u32,
    ) -> StoreResult<Vec<DocumentVersion>> {
        let all = self.work.documents.versions_of(project, document).rev();
        let meant = all.filter(|kept| before.is_none_or(|before| kept.version.id < before));
        Ok(most_of(meant.map(|kept| kept.version.clone()), most))
    }

    async fn version_text(
        &mut self,
        project: ProjectId,
        id: VersionId,
    ) -> StoreResult<Option<String>> {
        let kept = self.work.documents.versions.get(&(project, id));
        Ok(kept.and_then(|kept| Some(kept.text.as_deref()?.to_owned())))
    }

    async fn keep_document_file(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
        content: Vec<u8>,
    ) -> StoreResult<()> {
        let files = &mut self.work.documents.files;
        files
            .entry((project, digest.clone()))
            .or_insert_with(|| Arc::from(content));
        Ok(())
    }

    async fn document_file(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
    ) -> StoreResult<Option<Vec<u8>>> {
        let file = self.work.documents.files.get(&(project, digest.clone()));
        Ok(file.map(|content| content.to_vec()))
    }

    async fn drop_unheld_files(
        &mut self,
        project: ProjectId,
        digests: &BTreeSet<ContentDigest>,
    ) -> StoreResult<()> {
        let kept = &mut self.work.documents;
        for digest in digests {
            if !kept.is_file_held(project, digest) {
                kept.files.remove(&(project, digest.clone()));
            }
        }
        Ok(())
    }

    async fn versions_holding(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
    ) -> StoreResult<u64> {
        let all = self.work.documents.versions.iter();
        let holding = all.filter(|((of, _), kept)| {
            *of == project && kept.version.content.as_ref() == Some(digest)
        });
        Ok(holding.count() as u64)
    }

    async fn has_held(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        digest: &ContentDigest,
    ) -> StoreResult<bool> {
        let mut all = self.work.documents.versions.iter();
        Ok(all.any(|((of, _), kept)| {
            let version = &kept.version;
            *of == project
                && version.document == document
                && version.content.as_ref() == Some(digest)
        }))
    }

    async fn erase_contents(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        versions: &BTreeSet<VersionId>,
    ) -> StoreResult<()> {
        let kept = &mut self.work.documents;
        let last = kept.versions_of(project, document).next_back();
        let last = last.map(|last| last.version.id);
        for ((of, id), kept) in &mut kept.versions {
            let is_meant = *of == project && kept.version.document == document;
            if is_meant && versions.contains(id) && Some(*id) != last {
                kept.version.content = None;
                kept.text = None;
            }
        }
        kept.sendings.retain(|(of, _, _), sent| {
            let is_meant = *of == project && sent.document == document;
            !(is_meant && versions.contains(&sent.version) && Some(sent.version) != last)
        });
        Ok(())
    }
}

#[async_trait]
impl DocumentConflictRows for MemoryTx {
    async fn insert_conflict(
        &mut self,
        project: ProjectId,
        conflict: &DocumentConflict,
    ) -> StoreResult<()> {
        let conflicts = &mut self.work.documents.conflicts;
        insert_new(conflicts, (project, conflict.id), conflict.clone())
    }

    async fn update_conflict(
        &mut self,
        project: ProjectId,
        conflict: &DocumentConflict,
    ) -> StoreResult<()> {
        let conflicts = &mut self.work.documents.conflicts;
        let kept = conflicts.get_mut(&(project, conflict.id));
        kept.ok_or_else(|| unknown("the conflict to change"))?.state = conflict.state.clone();
        Ok(())
    }

    async fn conflict(
        &mut self,
        project: ProjectId,
        id: ConflictId,
    ) -> StoreResult<Option<DocumentConflict>> {
        Ok(self.work.documents.conflicts.get(&(project, id)).cloned())
    }

    async fn conflicts(
        &mut self,
        project: ProjectId,
        filter: ConflictFilter,
        after: Option<ConflictId>,
        most: u32,
    ) -> StoreResult<Vec<DocumentConflict>> {
        let all = self.work.documents.conflicts.iter();
        let meant = all.filter(|((of, id), conflict)| {
            let is_open = matches!(conflict.state, ConflictState::Open(_));
            *of == project
                && after.is_none_or(|after| *id > after)
                && filter.document.is_none_or(|of| conflict.document == of)
                && (filter.settled || is_open)
        });
        Ok(most_of(meant.map(|(_, conflict)| conflict.clone()), most))
    }

    async fn conflicts_holding(
        &mut self,
        project: ProjectId,
        files: &BTreeSet<ContentDigest>,
    ) -> StoreResult<BTreeSet<ConflictId>> {
        let all = self.work.documents.conflicts.iter();
        let holding = all.filter(|((of, _), conflict)| {
            *of == project && file_of(conflict).is_some_and(|file| files.contains(file))
        });
        Ok(holding.map(|((_, id), _)| *id).collect())
    }

    async fn insert_sending(
        &mut self,
        project: ProjectId,
        sending: &DocumentSending,
    ) -> StoreResult<()> {
        let key = (project, sending.by, sending.key.clone());
        insert_new(&mut self.work.documents.sendings, key, sending.clone())
    }

    async fn sending(
        &mut self,
        project: ProjectId,
        by: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<DocumentSending>> {
        let key = (project, by, key.clone());
        Ok(self.work.documents.sendings.get(&key).cloned())
    }
}

/// A store in memory keeps every text whole.
#[async_trait]
impl HistoryPacking for MemoryStore {
    async fn pack_history(&self, _: ProjectId, _: DocumentId) -> StoreResult<()> {
        Ok(())
    }
}
