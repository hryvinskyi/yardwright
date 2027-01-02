//! The documents of a project, their versions, and what two people made of one place of them.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_domain::document::{
    ContentDigest, Document, DocumentConflict, DocumentPath, DocumentVersion, FormerPath, NameKey,
};
use yw_domain::ids::{ConflictId, DocumentId, MemberId, ProjectId, VersionId};
use yw_domain::item::SendingKey;

use super::store::StoreResult;
use crate::records::{
    ConflictFilter, DocumentFilter, DocumentSending, DocumentsWithPaths, ListedDocument,
    VersionContent,
};

/// The documents, where they lie and where they lay.
#[async_trait]
pub trait DocumentRows: Send {
    /// Stores a new document. [`StoreError::Duplicate`](super::StoreError::Duplicate) when another one that is
    /// not removed lies at the path, as paths are compared.
    async fn insert_document(&mut self, project: ProjectId, document: &Document)
    -> StoreResult<()>;
    /// Replaces what is kept of a document; fails as [`Self::insert_document`] does.
    async fn update_document(&mut self, project: ProjectId, document: &Document)
    -> StoreResult<()>;
    /// The document of this id, a removed one too.
    async fn document(
        &mut self,
        project: ProjectId,
        id: DocumentId,
    ) -> StoreResult<Option<Document>>;
    /// Every document that has, or once had, one of these names, removed ones too.
    async fn documents_named(
        &mut self,
        project: ProjectId,
        names: &BTreeSet<NameKey>,
    ) -> StoreResult<DocumentsWithPaths>;
    /// At most `most` documents in the order of their ids, those after `after`.
    async fn documents(
        &mut self,
        project: ProjectId,
        filter: &DocumentFilter,
        after: Option<DocumentId>,
        most: u32,
    ) -> StoreResult<Vec<ListedDocument>>;
    /// How many documents the project has, without the removed ones.
    async fn document_count(&mut self, project: ProjectId) -> StoreResult<u64>;
    /// At most `most` notes that are not removed and whose latest version came after `version`, in the order
    /// of these versions.
    async fn notes_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
        most: u32,
    ) -> StoreResult<Vec<Document>>;
    /// At most `most` documents whose latest version came after `version`, files and removed ones too, in the
    /// order of these versions.
    async fn documents_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
        most: u32,
    ) -> StoreResult<Vec<Document>>;
    /// How many notes [`Self::notes_after`] has in all.
    async fn note_count_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
    ) -> StoreResult<u64>;
    /// How many notes have a number above `document`, or a latest version after `version`, without the removed
    /// ones.
    async fn note_count_beyond(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        version: VersionId,
    ) -> StoreResult<u64>;
    /// Stores a path that a document has left, or how far its links are rewritten.
    async fn put_former_path(&mut self, project: ProjectId, path: &FormerPath) -> StoreResult<()>;
    /// Forgets that a document ever left a path.
    async fn delete_former_path(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<()>;
    /// The paths whose links are still being rewritten, those looked through the least first.
    async fn rewriting_paths(&mut self, project: ProjectId) -> StoreResult<Vec<FormerPath>>;
    /// The projects with such paths, without those that take no changes.
    async fn rewriting_projects(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Keeps that a link in the document `within` still names a path that `leads_to` has left, as its place can
    /// say no other.
    async fn put_link_left(
        &mut self,
        project: ProjectId,
        within: DocumentId,
        leads_to: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<()>;
    /// Forgets every such link in a document.
    async fn delete_links_left(
        &mut self,
        project: ProjectId,
        within: DocumentId,
    ) -> StoreResult<()>;
    /// The documents with such a link to `leads_to` by this path.
    async fn links_left(
        &mut self,
        project: ProjectId,
        leads_to: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<Vec<DocumentId>>;
}

/// The versions of the documents and what they hold.
#[async_trait]
pub trait DocumentVersionRows: Send {
    /// The latest version in the project, of any document.
    async fn last_version(&mut self, project: ProjectId) -> StoreResult<Option<VersionId>>;
    /// Stores a version after the last one of its document, which is the one it names as the one before it.
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when another version follows that one.
    async fn insert_version(
        &mut self,
        project: ProjectId,
        version: &DocumentVersion,
        content: VersionContent,
    ) -> StoreResult<()>;
    /// The version of this id.
    async fn version(
        &mut self,
        project: ProjectId,
        id: VersionId,
    ) -> StoreResult<Option<DocumentVersion>>;
    /// At most `most` versions of a document, the latest first: those before `before`, or from the latest on.
    async fn versions_of(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        before: Option<VersionId>,
        most: u32,
    ) -> StoreResult<Vec<DocumentVersion>>;
    /// The text of a version; `None` for a file and for a text that was erased.
    async fn version_text(
        &mut self,
        project: ProjectId,
        id: VersionId,
    ) -> StoreResult<Option<String>>;
    /// Keeps a file that no version holds yet; one that is there already stays.
    async fn keep_document_file(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
        content: Vec<u8>,
    ) -> StoreResult<()>;
    /// A file that a version or an open conflict holds.
    async fn document_file(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
    ) -> StoreResult<Option<Vec<u8>>>;
    /// Deletes the files among these that neither a version nor an open conflict holds.
    async fn drop_unheld_files(
        &mut self,
        project: ProjectId,
        digests: &BTreeSet<ContentDigest>,
    ) -> StoreResult<()>;
    /// How many versions hold this.
    async fn versions_holding(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
    ) -> StoreResult<u64>;
    /// Whether a version of the document holds this.
    async fn has_held(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        digest: &ContentDigest,
    ) -> StoreResult<bool>;
    /// Erases what these versions of a document hold and the digests of that. The latest version stays as it
    /// is, whatever is asked, and so does a file, which [`Self::drop_unheld_files`] deletes.
    async fn erase_contents(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        versions: &BTreeSet<VersionId>,
    ) -> StoreResult<()>;
}

/// The conflicts of the documents, and the sendings that changed them.
#[async_trait]
pub trait DocumentConflictRows: Send {
    /// Stores a new conflict.
    async fn insert_conflict(
        &mut self,
        project: ProjectId,
        conflict: &DocumentConflict,
    ) -> StoreResult<()>;
    /// Replaces where a conflict stands.
    async fn update_conflict(
        &mut self,
        project: ProjectId,
        conflict: &DocumentConflict,
    ) -> StoreResult<()>;
    /// The conflict of this id.
    async fn conflict(
        &mut self,
        project: ProjectId,
        id: ConflictId,
    ) -> StoreResult<Option<DocumentConflict>>;
    /// At most `most` conflicts in the order of their ids, those after `after`.
    async fn conflicts(
        &mut self,
        project: ProjectId,
        filter: ConflictFilter,
        after: Option<ConflictId>,
        most: u32,
    ) -> StoreResult<Vec<DocumentConflict>>;
    /// The open conflicts whose other edition is one of these files.
    async fn conflicts_holding(
        &mut self,
        project: ProjectId,
        files: &BTreeSet<ContentDigest>,
    ) -> StoreResult<BTreeSet<ConflictId>>;
    /// Stores what a sending did; [`StoreError::Duplicate`](super::StoreError::Duplicate) when its member sent
    /// something under the key before.
    async fn insert_sending(
        &mut self,
        project: ProjectId,
        sending: &DocumentSending,
    ) -> StoreResult<()>;
    /// What this member sent under a key.
    async fn sending(
        &mut self,
        project: ProjectId,
        by: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<DocumentSending>>;
}

/// Makes the texts of earlier versions small. A version is stored as it came, and takes less room once another
/// one has followed it.
#[async_trait]
pub trait HistoryPacking: Send + Sync {
    /// Packs the texts of a document that are not packed yet. Nothing else depends on it: a text that is not
    /// packed reads like any other, so what is left when this fails is packed the next time.
    async fn pack_history(&self, project: ProjectId, document: DocumentId) -> StoreResult<()>;
}
