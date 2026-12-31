//! What the store keeps of a project's documents beside the documents themselves, and how one is named.

use std::fmt;

use yw_domain::document::{ContentDigest, Document, DocumentPath, DocumentVersion, FormerPath};
use yw_domain::ids::{ConflictId, DocumentId, MemberId, VersionId};
use yw_domain::item::SendingKey;

/// How a request names a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentAt {
    /// By where it lies, or lay once.
    Path(DocumentPath),
    /// By its id.
    Id(DocumentId),
}

/// The path, or the id behind a sign that no path has.
impl fmt::Display for DocumentAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(path) => write!(f, "{path}"),
            Self::Id(id) => write!(f, "#{id}"),
        }
    }
}

/// What a version of a document brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionContent {
    /// A text.
    Text(String),
    /// A file.
    File(Vec<u8>),
    /// What the version before it holds.
    AsBefore,
}

/// Some documents, with every path that each of them has left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentsWithPaths {
    /// The documents, in the order of their ids.
    pub documents: Vec<Document>,
    /// The paths that they have left.
    pub former: Vec<FormerPath>,
}

/// A document in a list, with its latest version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedDocument {
    /// The document.
    pub document: Document,
    /// Its latest version.
    pub head: DocumentVersion,
}

/// Which documents a list holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentFilter {
    /// Those in this folder and in the folders in it; every one for `None`.
    pub folder: Option<DocumentPath>,
    /// Those that are removed, instead of those that are there.
    pub removed: bool,
}

/// Which conflicts a list holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConflictFilter {
    /// Those of this document; of every one for `None`.
    pub document: Option<DocumentId>,
    /// Those that are settled too.
    pub settled: bool,
}

/// What one sending to a document did, kept so that the same one repeated does nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSending {
    /// Who sent it.
    pub by: MemberId,
    /// The key it came under.
    pub key: SendingKey,
    /// The digest of all that was asked, by which another request under the same key is told.
    pub asked: ContentDigest,
    /// The document.
    pub document: DocumentId,
    /// The latest version of the document after it.
    pub version: VersionId,
    /// The conflicts it left.
    pub conflicts: Vec<ConflictId>,
}
