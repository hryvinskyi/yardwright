//! A file attached to an item or to a note on it: what it is called, what kind of content it holds,
//! where it stands, how many there may be, and who removes one.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::error::ItemError;
use super::note::Note;
use crate::event::{EventKind, HandledFile};
use crate::ids::{FileId, ItemId, MemberId, NoteId};
use crate::run::RunKey;
use crate::text::{has_control, hides_or_breaks, is_slug, string_value};

/// The name of a file: 1 to 200 bytes after trimming, a single name rather than a path, with no
/// control character and none that breaks a line or that a reader is not shown. Not every file system
/// takes each such name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FileName(String);

impl FileName {
    /// The longest name, in bytes.
    pub const LONGEST: usize = 200;

    /// Parses a name, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`ItemError::FileName`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        let name = text.trim();
        let is_path = name.contains(['/', '\\']) || matches!(name, "." | "..");
        let hidden = has_control(name) || name.chars().any(hides_or_breaks);
        if name.is_empty() || name.len() > Self::LONGEST || is_path || hidden {
            return Err(ItemError::FileName);
        }
        Ok(Self(name.to_owned()))
    }
}

string_value!(FileName, ItemError);

/// The name a client gives to one sending of something new, by which the same sending repeated after
/// a lost answer finds what it made: 1 to 64 lowercase letters, digits or dashes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SendingKey(String);

impl SendingKey {
    /// Parses a key.
    ///
    /// # Errors
    /// [`ItemError::SendingKey`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        if is_slug(text, 64, &['-']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ItemError::SendingKey)
        }
    }

    /// The key of what is made for the answer of `run`. A run's key is of the same characters, and
    /// short enough to follow the word.
    pub(crate) fn of_the_answer_of(run: &RunKey) -> Self {
        Self(format!("answered-{run}"))
    }

    /// The key these 32 bytes spell, such as a digest of what is sent: the same thing sent again
    /// goes under the same key.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        let mut key = String::with_capacity(64);
        for byte in bytes {
            let _ = write!(key, "{byte:02x}");
        }
        Self(key)
    }
}

string_value!(SendingKey, ItemError);

/// What a file holds, told from its content and never from its name or from what a client says it
/// is: a page shows a picture or a text by it, and hands everything else over to be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// A PNG picture.
    Png,
    /// A JPEG picture.
    Jpeg,
    /// A GIF picture.
    Gif,
    /// A WebP picture.
    Webp,
    /// Text in UTF-8, of any format: a log, a program, a page.
    Text,
    /// Anything else.
    Other,
}

impl FileKind {
    /// Every kind.
    pub const ALL: [Self; 6] = [
        Self::Png,
        Self::Jpeg,
        Self::Gif,
        Self::Webp,
        Self::Text,
        Self::Other,
    ];

    /// The kind of a file that holds `content`. A picture is told by its signature, and a text by
    /// being UTF-8 without a NUL.
    pub fn of(content: &[u8]) -> Self {
        match content {
            [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Self::Png,
            [0xff, 0xd8, 0xff, ..] => Self::Jpeg,
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Self::Gif,
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..,
            ] => Self::Webp,
            _ if !content.contains(&0) && std::str::from_utf8(content).is_ok() => Self::Text,
            _ => Self::Other,
        }
    }

    /// The stable name (`png`, `jpeg`, `gif`, `webp`, `text`, `other`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Text => "text",
            Self::Other => "other",
        }
    }

    /// Parses a kind by its stable name.
    ///
    /// # Errors
    /// [`ItemError::FileKind`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or(ItemError::FileKind)
    }

    /// The media type the file is served as. A text is served as plain text whatever it is written
    /// in, so that no browser runs or renders it.
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Text => "text/plain; charset=utf-8",
            Self::Other => "application/octet-stream",
        }
    }

    /// Whether it is a picture, the one thing a browser is allowed to show from yw's address.
    pub const fn is_picture(self) -> bool {
        matches!(self, Self::Png | Self::Jpeg | Self::Gif | Self::Webp)
    }
}

/// Where a file stands on its item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePlace {
    /// On the item itself.
    Item,
    /// On this note of the item.
    Note(NoteId),
    /// Nowhere yet: it was sent for a note that is not written. Only its author sees it.
    Draft,
}

/// A file attached to an item, without its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedFile {
    /// Its id.
    pub id: FileId,
    /// The item.
    pub item: ItemId,
    /// Where it stands on the item.
    pub place: FilePlace,
    /// What it is called.
    pub name: FileName,
    /// What it holds.
    pub kind: FileKind,
    /// How many bytes it holds.
    pub size: u64,
    /// Who attached it.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
}

impl AttachedFile {
    /// The most bytes one file holds.
    pub const MOST_BYTES: u64 = 10 * MB;
    /// The most files that stand on an item itself.
    pub const MOST_ON_ITEM: usize = 50;
    /// The most files one note has.
    pub const MOST_ON_NOTE: usize = 10;
    /// The most files one member has waiting for a note of one item.
    pub const MOST_DRAFTS: usize = 20;
    /// The most bytes the files of one project hold together, unless the server's operator says
    /// otherwise.
    pub const MOST_IN_PROJECT: u64 = GB;

    /// Whether `member` is told of the file: everyone in the project is, and of a draft its author
    /// alone.
    pub fn is_shown_to(&self, member: MemberId) -> bool {
        self.place != FilePlace::Draft || self.by == member
    }

    /// Whether `member` may remove the file: whoever attached it, and an admin, since a file takes
    /// room everyone shares and may hold what should never have been shared.
    pub fn may_remove(&self, member: MemberId, is_admin: bool) -> bool {
        self.by == member || (is_admin && self.is_shown_to(member))
    }

    /// The event of attaching the file; `None` for one that waits for a note or stands on one, which
    /// the event of the note tells of.
    pub fn attached(&self) -> Option<EventKind> {
        (self.place == FilePlace::Item).then(|| EventKind::FileAttached(self.handled(self.by)))
    }

    /// The event of removing the file, as `by`; `None` for a draft, which nobody else saw.
    ///
    /// # Errors
    /// [`FileRefused::NotYours`] for a file another member attached, unless `by` is an admin.
    pub fn remove(&self, by: MemberId, is_admin: bool) -> Result<Option<EventKind>, FileRefused> {
        if !self.may_remove(by, is_admin) {
            return Err(FileRefused::NotYours);
        }
        Ok((self.place != FilePlace::Draft).then(|| EventKind::FileRemoved(self.handled(by))))
    }

    fn handled(&self, by: MemberId) -> HandledFile {
        HandledFile {
            item: self.item,
            file: self.id,
            by,
            name: self.name.clone(),
        }
    }
}

/// The files a member names to send with a note, each once: at most
/// [`AttachedFile::MOST_ON_NOTE`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteFiles(BTreeSet<FileId>);

impl NoteFiles {
    /// Takes the files named; one named twice counts once.
    ///
    /// # Errors
    /// [`FileRefused::TooManyOnNote`] when there are more than a note takes.
    pub fn of(named: impl IntoIterator<Item = FileId>) -> Result<Self, FileRefused> {
        let files: BTreeSet<FileId> = named.into_iter().collect();
        if files.len() > AttachedFile::MOST_ON_NOTE {
            return Err(FileRefused::TooManyOnNote);
        }
        Ok(Self(files))
    }

    /// The files, by id.
    pub fn iter(&self) -> impl Iterator<Item = FileId> + '_ {
        self.0.iter().copied()
    }

    /// Whether no file goes with the note.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Lets the files go with `note`, which its author is writing: each waits for one of theirs, on
    /// the same item. `found` are those of the files that there are.
    ///
    /// # Errors
    /// [`FileRefused::Gone`] naming every other file, another member's draft among them.
    pub fn go_with(&self, note: &Note, found: &[AttachedFile]) -> Result<(), FileRefused> {
        let waiting: BTreeSet<FileId> = found
            .iter()
            .filter(|file| file.place == FilePlace::Draft)
            .filter(|file| file.by == note.by && file.item == note.item)
            .map(|file| file.id)
            .collect();
        let files: Vec<FileId> = self.0.difference(&waiting).copied().collect();
        if files.is_empty() {
            Ok(())
        } else {
            Err(FileRefused::Gone { files })
        }
    }
}

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;

/// A number of bytes as a person reads it: `640 bytes`, `12 KB`, `1.5 MB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileSize(pub u64);

impl fmt::Display for FileSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bytes = self.0;
        let (unit, name) = match bytes {
            1 => return f.write_str("1 byte"),
            0..KB => return write!(f, "{bytes} bytes"),
            KB..MB => (KB, "KB"),
            MB..GB => (MB, "MB"),
            GB.. => (GB, "GB"),
        };
        let whole = bytes / unit;
        let tenth = bytes % unit * 10 / unit;
        if tenth == 0 || unit == KB {
            write!(f, "{whole} {name}")
        } else {
            write!(f, "{whole}.{tenth} {name}")
        }
    }
}

/// What a file sent now has to fit beside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileRoom {
    /// How many files stand on the item itself; for a draft, how many its author has waiting for
    /// a note of the item.
    pub beside: usize,
    /// How many bytes the project's files hold.
    pub used: u64,
    /// How many they may hold.
    pub limit: u64,
}

impl FileRoom {
    /// Lets a file of `size` bytes in, a draft or one of the item itself.
    ///
    /// # Errors
    /// [`FileRefused::Empty`], [`FileRefused::TooLarge`], [`FileRefused::TooMany`] and
    /// [`FileRefused::Full`], in this order.
    pub const fn admit(&self, draft: bool, size: u64) -> Result<(), FileRefused> {
        let most = if draft {
            AttachedFile::MOST_DRAFTS
        } else {
            AttachedFile::MOST_ON_ITEM
        };
        if size == 0 {
            return Err(FileRefused::Empty);
        }
        if size > AttachedFile::MOST_BYTES {
            return Err(FileRefused::TooLarge);
        }
        if self.beside >= most {
            return Err(FileRefused::TooMany { limit: most });
        }
        if self.used.saturating_add(size) > self.limit {
            return Err(FileRefused::Full {
                limit: self.limit,
                used: self.used,
            });
        }
        Ok(())
    }
}

/// Why a file is not attached, not sent with a note or not removed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FileRefused {
    /// It holds nothing.
    #[error("the file is empty, so there is nothing to attach")]
    Empty,
    /// It holds more than one file may.
    #[error("a file holds at most {}", FileSize(AttachedFile::MOST_BYTES))]
    TooLarge,
    /// As many files as there may be are there already.
    #[error("there are {limit} files here already, as many as there may be; remove one first")]
    TooMany {
        /// How many there may be.
        limit: usize,
    },
    /// More files are named than one note takes.
    #[error("a comment takes at most {} files", AttachedFile::MOST_ON_NOTE)]
    TooManyOnNote,
    /// Files named with a note are not there to be sent with it.
    #[error("{}", gone_sentence(files))]
    Gone {
        /// Each of them.
        files: Vec<FileId>,
    },
    /// The project's files would hold more than they may.
    #[error("{}", full_sentence(*limit, *used))]
    Full {
        /// How many bytes they may hold.
        limit: u64,
        /// How many they hold.
        used: u64,
    },
    /// Its sender gave another file this key.
    #[error("this key was given to another file; send this one under a key of its own")]
    KeyTaken,
    /// Another member attached it.
    #[error("only the member who attached a file, or an admin, removes it")]
    NotYours,
}

fn gone_sentence(files: &[FileId]) -> String {
    let (last, others) = match files {
        [others @ .., last] if !others.is_empty() => (last, others),
        _ => {
            let file = files.iter().map(ToString::to_string).collect::<String>();
            return format!(
                "file {file} is not waiting to be sent with this comment; attach it again"
            );
        }
    };
    let others: Vec<String> = others.iter().map(ToString::to_string).collect();
    format!(
        "files {} and {last} are not waiting to be sent with this comment; attach them again",
        others.join(", ")
    )
}

fn full_sentence(limit: u64, used: u64) -> String {
    if limit == 0 {
        return "this server takes no files; its operator can allow them".to_owned();
    }
    format!(
        "the project's files hold {} of the {} they may, and this one does not fit; remove some, or ask the server's operator for more room",
        FileSize(used),
        FileSize(limit),
    )
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
