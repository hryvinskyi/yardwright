//! The files of a work item.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::{FileId, NoteId};
use yw_domain::item::{FileName, SendingKey};
use yw_domain::run::order::ItemDigest;

/// A file attached to an item or to a note on it, without what it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFile {
    /// Its id, which reading and removing it name.
    pub id: FileId,
    /// The note it stands on; `None` for a file of the item itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<NoteId>,
    /// What it is called.
    pub name: FileName,
    /// What it holds, as the server told from the content; a newer server may add kinds.
    pub kind: String,
    /// The media type it is served as.
    pub media_type: String,
    /// How many bytes it holds.
    pub size: u64,
    /// Who attached it.
    pub by: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The query of `POST /v1/items/{id}/files`; the body is what the file holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewFile {
    /// What it is called.
    pub name: FileName,
    /// The key of this sending: the same one sent again finds the file it stored.
    pub key: SendingKey,
    /// Whether it waits for the note that names it, rather than standing on the item.
    pub draft: bool,
}

/// The answer of attaching a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attached {
    /// The file.
    pub file: ItemFile,
    /// Whether the same key stored it before.
    pub existing: bool,
}

/// `GET /v1/items/{id}/files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFiles {
    /// Every file of the item and of the notes on it, in the order they were attached.
    pub files: Vec<ItemFile>,
    /// The digest of what the item said to do when they were listed, its own files among it.
    pub digest: ItemDigest,
}

/// The answer of removing a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRemoved {
    /// Whether there was such a file.
    pub removed: bool,
}
