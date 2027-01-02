//! What two people made of one place of a document, kept until somebody says which of them counts.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::version::{ContentDigest, DocumentAuthor};
use crate::ids::{ConflictId, DocumentId, MemberId, VersionId};
use crate::run::RunKey;

/// An edition that is not in the document, as somebody else had changed the same place before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentConflict {
    /// Its id.
    pub id: ConflictId,
    /// The document.
    pub document: DocumentId,
    /// The version that the edition was made from.
    pub from: VersionId,
    /// The version whose place it stands against.
    pub against: VersionId,
    /// Who made it.
    pub authors: Vec<DocumentAuthor>,
    /// The run whose agent made it.
    pub run: Option<RunKey>,
    /// When it was made.
    pub at: OffsetDateTime,
    /// Where it stands.
    pub state: ConflictState,
}

/// Where a conflict stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictState {
    /// Nobody has settled it.
    Open(Editions),
    /// It is settled, and its editions are erased: they are in the document or nobody needs them.
    Settled {
        /// How.
        end: ConflictEnd,
        /// Who settled it.
        by: MemberId,
        /// When.
        at: OffsetDateTime,
    },
}

/// How a conflict ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictEnd {
    /// The edition was put into the document.
    Taken,
    /// The document stayed as it was.
    Dropped,
}

/// The editions of one place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Editions {
    /// A piece of a text; an edition that has it not is empty.
    Text {
        /// Where the current edition begins in the version that the conflict stands against, in bytes.
        begins: u64,
        /// What both came from.
        common: String,
        /// The one that is in the document.
        current: String,
        /// The one that is not.
        other: String,
    },
    /// A whole file.
    File {
        /// What the edition holds that is not in the document. The two others are what the versions hold.
        other: ContentDigest,
    },
    /// The whole text of a note that was removed while somebody had changed it.
    Removed {
        /// What they had made it from.
        common: String,
        /// What they made of it.
        other: String,
    },
}
