//! The packs in which a snapshot is sent.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{
    BindingRow, FactsPart, FileEntry, MOST_PART_BYTES, MOST_PARTS, ObservationRow, TextPart,
    WitnessRow,
};
use crate::digest::{Digest, Digester};
use crate::gaps::Gap;
use crate::interfaces::InterfaceFact;
use crate::packages::Package;

/// The longest text of a pack, in bytes.
pub const MOST_PACK_BYTES: usize = 4 * 1024 * 1024;

/// The most bytes that a pack may have when it is sent compressed.
pub const MOST_SENT_BYTES: usize = 2 * 1024 * 1024;

/// How long the text of a pack is made while another one can follow, in bytes.
pub const USUAL_PACK_BYTES: usize = 1024 * 1024;

/// The longest row, in bytes, of a kind whose rows are short by their nature.
const MOST_ROW_BYTES: usize = 16 * 1024;

/// The size of the largest file that a snapshot may name, in bytes. A place in a file is counted by a
/// number that ends there.
const MOST_FILE_BYTES: u64 = 0xffff_ffff;

/// What the rows of a pack are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackKind {
    /// The files of the snapshot.
    Files,
    /// The facts of files.
    Facts,
    /// The packages.
    Packages,
    /// What documents say of interfaces.
    Interfaces,
    /// The builds and the programs outside that spoke, with the files each of them looked at.
    Witnesses,
    /// What they bound.
    Bindings,
    /// What reports of coverage saw.
    Observations,
    /// What is not known.
    Gaps,
    /// The texts of files.
    Texts,
}

/// Some rows of one kind.
///
/// Its text has one JSON value on each line: first the kind, the place and the number of rows, then
/// the rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pack {
    /// Where it stands among the packs of its kind, from zero. It is zero in every pack of a kind
    /// that is asked for by digest, so that the same rows have one text.
    pub place: u32,
    /// The rows.
    pub rows: PackRows,
}

/// The rows of a pack, all of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackRows {
    /// Files, in the order of their paths, which goes on from pack to pack.
    Files(Vec<FileEntry>),
    /// Parts of the facts of files.
    Facts(Vec<FactsPart>),
    /// Packages.
    Packages(Vec<Package>),
    /// What documents say of interfaces.
    Interfaces(Vec<InterfaceFact>),
    /// Builds and programs outside.
    Witnesses(Vec<WitnessRow>),
    /// Bindings.
    Bindings(Vec<BindingRow>),
    /// Observations.
    Observations(Vec<ObservationRow>),
    /// Gaps.
    Gaps(Vec<Gap>),
    /// Parts of the texts of files.
    Texts(Vec<TextPart>),
}

/// Why a pack cannot be written or read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PackError {
    /// Its text is longer than [`MOST_PACK_BYTES`].
    #[error("a pack is at most {MOST_PACK_BYTES} bytes long")]
    TooLarge,
    /// It is not the text of a pack.
    #[error("the pack cannot be read")]
    Unreadable,
    /// It has a place among packs that have no order.
    #[error("a pack of this kind has the place zero")]
    Place,
    /// It has another number of rows than it says.
    #[error("the pack has another number of rows than it says")]
    Rows,
    /// Its files are not in the order of their paths, or one is there twice.
    #[error("the files of the pack are not in the order of their paths")]
    Order,
    /// A part has a number that no text of facts or of a file has, or is longer than a part may be.
    #[error("a part of the pack has a number or a length that no part has")]
    Part,
    /// A gap names a repository. A pack is of one, and says so nowhere.
    #[error("a gap of the pack is of a repository of its own")]
    Elsewhere,
    /// A row is longer than one of its kind may be.
    #[error("a row of the pack is too long")]
    Row,
    /// A file is larger than any that is read.
    #[error("a file of the pack is larger than any that is read")]
    Size,
    /// Its text has another digest than it was sent under.
    #[error("the pack is not the one that its digest names")]
    Digest,
    /// The same rows have another text than this one.
    #[error("the pack is not written as it has to be")]
    NotCanonical,
}

/// What is sent of one kind that is not asked for by digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSummary {
    /// How many packs.
    pub packs: u32,
    /// How many rows in all of them.
    pub rows: u64,
    /// The digest over the digests of the packs in their order, so that a list which came in part
    /// is not taken for the whole.
    pub digest: Digest,
}

/// The first line of a pack.
#[derive(Serialize, Deserialize)]
struct Head {
    kind: PackKind,
    place: u32,
    rows: usize,
}

impl PackKind {
    /// The kinds of which a [`PackSummary`] says how much is sent, in the order in which they are
    /// checked: what comes later names what comes before.
    pub const PROMISED: [Self; 7] = [
        Self::Files,
        Self::Packages,
        Self::Interfaces,
        Self::Gaps,
        Self::Witnesses,
        Self::Bindings,
        Self::Observations,
    ];

    /// The name of the kind, as it stands in JSON.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Facts => "facts",
            Self::Packages => "packages",
            Self::Interfaces => "interfaces",
            Self::Witnesses => "witnesses",
            Self::Bindings => "bindings",
            Self::Observations => "observations",
            Self::Gaps => "gaps",
            Self::Texts => "texts",
        }
    }

    /// Whether the receiver asks for its rows by their digests. How many packs of such a kind are
    /// sent depends on what the receiver has, so no [`PackSummary`] promises them.
    pub const fn is_asked_for(self) -> bool {
        match self {
            Self::Facts | Self::Texts => true,
            Self::Files
            | Self::Packages
            | Self::Interfaces
            | Self::Witnesses
            | Self::Bindings
            | Self::Observations
            | Self::Gaps => false,
        }
    }
}

impl PackRows {
    /// What they are.
    pub const fn kind(&self) -> PackKind {
        match self {
            Self::Files(_) => PackKind::Files,
            Self::Facts(_) => PackKind::Facts,
            Self::Packages(_) => PackKind::Packages,
            Self::Interfaces(_) => PackKind::Interfaces,
            Self::Witnesses(_) => PackKind::Witnesses,
            Self::Bindings(_) => PackKind::Bindings,
            Self::Observations(_) => PackKind::Observations,
            Self::Gaps(_) => PackKind::Gaps,
            Self::Texts(_) => PackKind::Texts,
        }
    }

    /// How many there are.
    pub const fn len(&self) -> usize {
        match self {
            Self::Files(rows) => rows.len(),
            Self::Facts(rows) => rows.len(),
            Self::Packages(rows) => rows.len(),
            Self::Interfaces(rows) => rows.len(),
            Self::Witnesses(rows) => rows.len(),
            Self::Bindings(rows) => rows.len(),
            Self::Observations(rows) => rows.len(),
            Self::Gaps(rows) => rows.len(),
            Self::Texts(rows) => rows.len(),
        }
    }

    /// Whether there are none.
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Pack {
    /// What its rows are.
    pub const fn kind(&self) -> PackKind {
        self.rows.kind()
    }

    /// The text of the pack. Its digest is that of the pack.
    ///
    /// # Errors
    /// [`PackError::TooLarge`] when the text would be longer than a pack may be, and
    /// [`PackError::Place`] when the pack has a place that its kind does not have.
    pub fn encode(&self) -> Result<String, PackError> {
        match &self.rows {
            PackRows::Files(rows) => self.written(rows),
            PackRows::Facts(rows) => self.written(rows),
            PackRows::Packages(rows) => self.written(rows),
            PackRows::Interfaces(rows) => self.written(rows),
            PackRows::Witnesses(rows) => self.written(rows),
            PackRows::Bindings(rows) => self.written(rows),
            PackRows::Observations(rows) => self.written(rows),
            PackRows::Gaps(rows) => self.written(rows),
            PackRows::Texts(rows) => self.written(rows),
        }
    }

    /// Reads the text of a pack.
    ///
    /// # Errors
    /// [`PackError`] when it is not exactly what [`Pack::encode`] writes.
    pub fn decode(text: &str) -> Result<Self, PackError> {
        if text.len() > MOST_PACK_BYTES {
            return Err(PackError::TooLarge);
        }
        let (head, rows) = text.split_once('\n').ok_or(PackError::Unreadable)?;
        let head: Head = serde_json::from_str(head).map_err(|_| PackError::Unreadable)?;
        if rows.lines().count() != head.rows {
            return Err(PackError::Rows);
        }
        let rows = match head.kind {
            PackKind::Files => PackRows::Files(read(rows)?),
            PackKind::Facts => PackRows::Facts(read(rows)?),
            PackKind::Packages => PackRows::Packages(read(rows)?),
            PackKind::Interfaces => PackRows::Interfaces(read(rows)?),
            PackKind::Witnesses => PackRows::Witnesses(read(rows)?),
            PackKind::Bindings => PackRows::Bindings(read(rows)?),
            PackKind::Observations => PackRows::Observations(read(rows)?),
            PackKind::Gaps => PackRows::Gaps(read(rows)?),
            PackKind::Texts => PackRows::Texts(read(rows)?),
        };
        let pack = Self {
            place: head.place,
            rows,
        };
        pack.check()?;
        if pack.encode()? != text {
            return Err(PackError::NotCanonical);
        }
        Ok(pack)
    }

    /// Reads a pack that was sent under a digest.
    ///
    /// # Errors
    /// [`PackError::Digest`] when the text is another one, and else as [`Pack::decode`].
    pub fn open(digest: &Digest, text: &str) -> Result<Self, PackError> {
        if text.len() > MOST_PACK_BYTES {
            return Err(PackError::TooLarge);
        }
        if Digest::of(text.as_bytes()) != *digest {
            return Err(PackError::Digest);
        }
        Self::decode(text)
    }

    /// Whether each row is one that a pack may have. What the rows name need not be there.
    ///
    /// # Errors
    /// [`PackError`] with what is wrong with the first row that is not.
    pub fn check(&self) -> Result<(), PackError> {
        if self.place != 0 && self.kind().is_asked_for() {
            return Err(PackError::Place);
        }
        match &self.rows {
            PackRows::Files(files) => {
                if !files.is_sorted_by(|one, next| one.path < next.path) {
                    return Err(PackError::Order);
                }
                if files.iter().any(|file| file.size > MOST_FILE_BYTES) {
                    return Err(PackError::Size);
                }
                are_short(files)
            }
            PackRows::Facts(parts) => {
                let part = |part: &FactsPart| (part.part, part.parts, part.text.len());
                are_parts(parts.iter().map(part))
            }
            PackRows::Texts(parts) => {
                let part = |part: &TextPart| (part.part, part.parts, part.text.as_bytes().len());
                are_parts(parts.iter().map(part))
            }
            // These two hold lists, and the length of the pack is their limit.
            PackRows::Packages(_) | PackRows::Witnesses(_) => Ok(()),
            PackRows::Interfaces(rows) => are_short(rows),
            PackRows::Bindings(rows) => are_short(rows),
            PackRows::Observations(rows) => are_short(rows),
            PackRows::Gaps(rows) => {
                if rows.iter().any(|gap| gap.repository.is_some()) {
                    return Err(PackError::Elsewhere);
                }
                are_short(rows)
            }
        }
    }

    fn written<T: Serialize>(&self, rows: &[T]) -> Result<String, PackError> {
        if self.place != 0 && self.kind().is_asked_for() {
            return Err(PackError::Place);
        }
        let head = Head {
            kind: self.kind(),
            place: self.place,
            rows: rows.len(),
        };
        let mut text = line(&head)?;
        for row in rows {
            text.push_str(&line(row)?);
            if text.len() > MOST_PACK_BYTES {
                return Err(PackError::TooLarge);
            }
        }
        Ok(text)
    }
}

fn line(value: &impl Serialize) -> Result<String, PackError> {
    let mut line = serde_json::to_string(value).map_err(|_| PackError::Unreadable)?;
    line.push('\n');
    Ok(line)
}

fn are_short(rows: &[impl Serialize]) -> Result<(), PackError> {
    for row in rows {
        if line(row)?.len() > MOST_ROW_BYTES {
            return Err(PackError::Row);
        }
    }
    Ok(())
}

/// Whether all of them could be parts, each given by its number, how many there are, and its length.
fn are_parts(mut parts: impl Iterator<Item = (u32, u32, usize)>) -> Result<(), PackError> {
    let is_part =
        |(part, parts, length)| part < parts && parts <= MOST_PARTS && length <= MOST_PART_BYTES;
    if parts.all(is_part) {
        Ok(())
    } else {
        Err(PackError::Part)
    }
}

fn read<T: DeserializeOwned>(rows: &str) -> Result<Vec<T>, PackError> {
    rows.lines()
        .map(|row| serde_json::from_str(row).map_err(|_| PackError::Unreadable))
        .collect()
}

impl PackSummary {
    /// The summary of packs, given in their order by the digest and the number of rows of each.
    pub fn of(packs: impl IntoIterator<Item = (Digest, u64)>) -> Self {
        let mut digester = Digester::new();
        let (mut count, mut rows) = (0_u32, 0_u64);
        for (digest, held) in packs {
            digester.part(digest.as_bytes());
            count = count.saturating_add(1);
            rows = rows.saturating_add(held);
        }
        Self {
            packs: count,
            rows,
            digest: digester.finish(),
        }
    }
}

/// Says when a pack that is being made is full.
#[derive(Debug, Clone, Default)]
pub struct Fill {
    rows: usize,
    bytes: usize,
}

impl Fill {
    /// Whether the pack takes this row too, and counts it if so. It always takes one.
    ///
    /// # Errors
    /// [`PackError::Unreadable`] when the row cannot be written.
    pub fn takes(&mut self, row: &impl Serialize) -> Result<bool, PackError> {
        let bytes = self.bytes.saturating_add(line(row)?.len());
        if self.rows > 0 && bytes > USUAL_PACK_BYTES {
            return Ok(false);
        }
        self.rows += 1;
        self.bytes = bytes;
        Ok(true)
    }
}
