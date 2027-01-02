//! The documents of a project.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::document::{
    ConflictEnd, ContentDigest, DocumentPath, DocumentRole, Editions, VersionCause,
};
use yw_domain::handle::Handle;
use yw_domain::ids::{ConflictId, DocumentId, VersionId};
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;

/// How a request names a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentName {
    /// By where it lies, or lay once.
    Path(DocumentPath),
    /// By its id.
    Id(DocumentId),
}

/// A document as it is now, without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDocument {
    /// Its id, which stays when it moves.
    pub id: DocumentId,
    /// Where it lies; where it lay last, for one that is removed.
    pub path: DocumentPath,
    /// What it is: `note` or `file`; a newer server may add kinds.
    pub kind: String,
    /// Its latest version.
    pub version: VersionId,
    /// When it was removed.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub removed_at: Option<OffsetDateTime>,
}

/// Whoever wrote something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WrittenBy {
    /// A member.
    Member(Handle),
    /// Somebody who is no member, by the name they go by.
    Name(String),
}

/// Something of a kind that this client knows, or of one that a newer server added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OrNewer<T> {
    /// It is known.
    Known(T),
    /// It is not.
    Newer {
        /// The name of the kind.
        kind: String,
    },
}

/// A version of a document, without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownVersion {
    /// Its id. A later version, of any document, has a higher one.
    pub id: VersionId,
    /// The version before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<VersionId>,
    /// Where the document lay.
    pub path: DocumentPath,
    /// Who wrote it; nobody, when yw rewrote links for a person who has left the project.
    pub authors: Vec<WrittenBy>,
    /// The run whose agent wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
    /// Why it came to be.
    pub cause: OrNewer<VersionCause>,
    /// When it was written.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The digest of what it holds; `None` once an admin erased that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<ContentDigest>,
    /// How many bytes it holds, or held.
    pub size: u64,
    /// Whether it came with other ends of lines, or with a mark of the order of bytes.
    pub straightened: bool,
}

/// A document in one of its versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentInVersion {
    /// The document as it is now.
    pub document: KnownDocument,
    /// The version.
    pub shown: KnownVersion,
}

/// The answer of `GET /v1/knowledge/document`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentFacts {
    /// The document, in the version that was asked for.
    #[serde(flatten)]
    pub at: DocumentInVersion,
    /// What it is to the project now.
    pub role: DocumentRole,
}

/// The query of `GET /v1/knowledge/documents`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DocumentsQuery {
    /// Those below this folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<DocumentPath>,
    /// Those that are removed, instead of those that are there.
    pub removed: bool,
    /// Those after this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<DocumentId>,
    /// At most this many; as many as the server lists at once when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// A part of the list of documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentList {
    /// The documents in the order of their ids, each with its latest version.
    pub documents: Vec<DocumentInVersion>,
    /// What [`DocumentsQuery::after`] has to be for the next ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<DocumentId>,
}

/// A paragraph of a note, with all that a change of it has to name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteParagraph {
    /// The digest of what it says, whatever its lines and spaces are.
    pub fingerprint: String,
    /// The titles above it, from the outer one.
    pub headings: Vec<String>,
    /// Which one it is of those that say the same under the same headings, the first being 0.
    pub nth: usize,
    /// What it is; a newer server may add kinds.
    pub kind: String,
    /// Its text.
    pub text: String,
}

/// Some paragraphs of a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteParagraphs {
    /// The note. They are those of its latest version.
    pub document: KnownDocument,
    /// The paragraphs.
    pub paragraphs: Vec<NoteParagraph>,
    /// How many follow them.
    pub left_out: usize,
}

/// Some versions of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentHistory {
    /// The document as it is now.
    pub document: KnownDocument,
    /// The versions, the latest first.
    pub versions: Vec<KnownVersion>,
    /// The version before which the earlier ones are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<VersionId>,
}

/// An edition that is not in the document, as somebody else had changed the same place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    /// Its id.
    pub id: ConflictId,
    /// The document.
    pub document: DocumentId,
    /// The version that the edition was made from.
    pub from: VersionId,
    /// The version whose place it stands against.
    pub against: VersionId,
    /// The run whose agent made the edition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
    /// When it was made.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The editions, while it is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editions: Option<OrNewer<Editions>>,
    /// How it ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<ConflictEnd>,
    /// When it ended.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub settled_at: Option<OffsetDateTime>,
}

/// A conflict in a list, with the names of those in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedConflict {
    /// The conflict.
    #[serde(flatten)]
    pub conflict: Conflict,
    /// Where its document lies.
    pub path: DocumentPath,
    /// Who made the edition.
    pub authors: Vec<WrittenBy>,
    /// Who settled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_by: Option<Handle>,
}

/// A part of the list of conflicts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflicts {
    /// The conflicts in the order in which they appeared.
    pub conflicts: Vec<ListedConflict>,
    /// The conflict after which the next ones are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<ConflictId>,
}

/// The query of `PUT /v1/knowledge/document`; the body is what the document is to hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WriteDocument {
    /// The document.
    #[serde(flatten)]
    pub document: DocumentName,
    /// The key of this sending: the same one sent again does nothing.
    pub key: SendingKey,
    /// The version that the content was made from; `None` for a new document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<VersionId>,
    /// Whether most of the text may go.
    pub accept_loss: bool,
    /// The run whose agent writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
}

/// A paragraph that a change names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedParagraph {
    /// Its fingerprint.
    pub fingerprint: String,
    /// The titles above it, all of them or the last ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headings: Option<Vec<String>>,
    /// Which one it is of those with this fingerprint under the same headings, the first being 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nth: Option<usize>,
}

/// One change of a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum NoteEdit {
    /// Puts a text in place of a paragraph.
    Replace {
        /// The paragraph.
        #[serde(flatten)]
        paragraph: NamedParagraph,
        /// The text.
        text: String,
    },
    /// Takes a paragraph out.
    Remove {
        /// The paragraph.
        #[serde(flatten)]
        paragraph: NamedParagraph,
    },
    /// Puts a text below a paragraph.
    After {
        /// The paragraph.
        #[serde(flatten)]
        paragraph: NamedParagraph,
        /// The text.
        text: String,
    },
    /// Puts a text at the end of what stands right under a heading.
    Under {
        /// The titles that lead to the heading, all of them or the last ones.
        headings: Vec<String>,
        /// The text.
        text: String,
    },
}

/// The body of `POST /v1/knowledge/document/edit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EditNote {
    /// The note.
    #[serde(flatten)]
    pub document: DocumentName,
    /// The key of this sending: the same one sent again does nothing.
    pub key: SendingKey,
    /// The changes, each of the text as it is now. All of them are made, or none.
    pub edits: Vec<NoteEdit>,
    /// The run whose agent changes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
}

/// The body of `POST /v1/knowledge/document/move`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MoveDocument {
    /// The document.
    #[serde(flatten)]
    pub document: DocumentName,
    /// Where it is to lie.
    pub to: DocumentPath,
    /// The version that the member saw.
    pub from: VersionId,
    /// The run whose agent moves it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
}

/// The body of `POST /v1/knowledge/document/remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RemoveDocument {
    /// The document.
    #[serde(flatten)]
    pub document: DocumentName,
    /// The latest version, as the member saw it.
    pub from: VersionId,
    /// The run whose agent removes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
}

/// The body of `POST /v1/knowledge/document/restore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestoreDocument {
    /// The document.
    #[serde(flatten)]
    pub document: DocumentName,
    /// The latest version, as the member saw it.
    pub from: VersionId,
    /// The version whose content it is to get; `None` for what it held last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<VersionId>,
    /// Where a removed document is to lie; `None` for where it lay last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<DocumentPath>,
    /// The run whose agent brings it back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
}

/// The body of `POST /v1/knowledge/document/erase`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EraseVersions {
    /// The document.
    #[serde(flatten)]
    pub document: DocumentName,
    /// The versions.
    pub versions: BTreeSet<VersionId>,
}

/// The body of `POST /v1/knowledge/conflicts/{id}/settle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SettleConflict {
    /// Whether the edition goes into the document.
    pub end: ConflictEnd,
    /// The run whose agent settles it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
}

/// A document and where it lies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentPlace {
    /// The document.
    pub id: DocumentId,
    /// Where it lies.
    pub path: DocumentPath,
}

/// Whose a name is besides the document that got or lost it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Naming {
    /// The other documents with the name.
    pub others: Vec<DocumentPlace>,
    /// The document to which a link leads that says the name alone; `None` when it can mean several or none.
    pub leads_to: Option<DocumentPlace>,
    /// The documents to which the path or the name belonged once, and that have another one now.
    pub before: Vec<DocumentPlace>,
}

/// What a change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeOutcome {
    /// The document got a version.
    Written,
    /// It stays as it was.
    Unchanged,
    /// The same request had come before.
    Existing,
}

/// What became of a change of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentChange {
    /// The document as it is now.
    pub document: KnownDocument,
    /// The version that was its latest once the change was made.
    pub version: VersionId,
    /// What was done.
    pub outcome: ChangeOutcome,
    /// What was not put into the document, as somebody else had changed the same place.
    pub conflicts: Vec<Conflict>,
    /// Whose the name is that the document got with the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub naming: Option<Naming>,
    /// Whose the name is that the document lost with the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_name: Option<Naming>,
}

/// What came of bringing something back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentRestored {
    /// What became of the document.
    #[serde(flatten)]
    pub change: DocumentChange,
    /// The documents to which links in the text lead now, and did not when it was written.
    pub led_elsewhere: Vec<DocumentPlace>,
}

/// What was erased, and where the same is kept still.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionsErased {
    /// The versions that held something and hold nothing any more.
    pub erased: BTreeSet<VersionId>,
    /// How many other versions in the project hold the same as one of those erased now did.
    pub held_elsewhere: u64,
    /// The open conflicts that were made from one of them or against it, and those of any document whose file one
    /// of them held until now: of an erasure sent again only the first.
    pub conflicts: BTreeSet<ConflictId>,
}
