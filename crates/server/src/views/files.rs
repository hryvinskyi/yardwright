//! The files of an item as the routes answer them.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::NamedFile;
use yw_domain::handle::Handle;
use yw_domain::ids::{FileId, NoteId};
use yw_domain::item::{FileName, FilePlace};

/// A file attached to an item or to a note on it, without what it holds.
#[derive(Debug, Serialize)]
pub struct FileView {
    /// Its id, which reading and removing it name.
    pub id: FileId,
    /// The note it stands on; left out of a file of the item itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<NoteId>,
    /// What it is called.
    pub name: FileName,
    /// What it holds, told from the content: `png`, `jpeg`, `gif`, `webp`, `text` or `other`.
    pub kind: &'static str,
    /// The media type it is served as.
    pub media_type: &'static str,
    /// How many bytes it holds.
    pub size: u64,
    /// Who attached it.
    pub by: Handle,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
}

impl FileView {
    /// The view of a file.
    pub fn of(named: NamedFile) -> Self {
        let NamedFile { file, by } = named;
        Self {
            id: file.id,
            note: match file.place {
                FilePlace::Note(note) => Some(note),
                FilePlace::Item | FilePlace::Draft => None,
            },
            name: file.name,
            kind: file.kind.as_str(),
            media_type: file.kind.media_type(),
            size: file.size,
            by,
            at: file.at,
        }
    }

    /// The views of several files, in their order.
    pub fn of_all(files: Vec<NamedFile>) -> Vec<Self> {
        files.into_iter().map(Self::of).collect()
    }
}
