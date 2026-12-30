//! The packs in which a snapshot is sent.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{FactsPart, TextPart};
use crate::digest::{Digest, Digester};
use crate::evidence::TestResult;
use crate::facts::LocalId;
use crate::gaps::Gap;
use crate::interfaces::InterfaceFact;
use crate::names::{Language, RelativePath};
use crate::packages::Package;
use crate::reader::{BindingSource, BindingTarget};
use crate::snapshot::Revision;

/// The longest text of a pack, in bytes.
pub const MOST_PACK_BYTES: usize = 4 * 1024 * 1024;

/// The most bytes that a pack may have when it is sent compressed.
pub const MOST_SENT_BYTES: usize = 2 * 1024 * 1024;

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
    /// What builds and programs outside bound.
    Bindings,
    /// What reports of coverage saw.
    Observations,
    /// What is not known.
    Gaps,
    /// The texts of files.
    Texts,
}

/// A file of a snapshot, by what was read and what was concluded from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// The path.
    pub path: RelativePath,
    /// The digest of the bytes.
    pub content: Digest,
    /// The digest of the facts.
    pub facts: Digest,
    /// The language it was read as.
    pub language: Language,
    /// How many bytes it has.
    pub size: u64,
}

/// A declaration or a reference of a snapshot, named so that it is found again in another store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactsEnd {
    /// The file.
    pub path: RelativePath,
    /// The digest of the facts in which the id has its meaning.
    pub facts: Digest,
    /// The id in those facts.
    pub local: LocalId,
}

/// The word of a build or of a program outside where a reference leads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingRow {
    /// The reference.
    pub reference: FactsEnd,
    /// What it leads to.
    pub target: BindingTarget<FactsEnd>,
    /// Whose word it is.
    pub source: BindingSource,
    /// The revision it was said of.
    pub revision: Revision,
}

/// A run of a declaration that a report of coverage saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservationRow {
    /// The declaration.
    pub target: FactsEnd,
    /// The digest of the report.
    pub report: Digest,
    /// The test; none when the report does not tell its tests apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<String>,
    /// How the test ended.
    pub result: TestResult,
    /// The revision the test ran on.
    pub revision: Revision,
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
    /// Whether the receiver asks for its rows by their digests. How many packs of such a kind are
    /// sent depends on what the receiver has, so no [`PackSummary`] promises them.
    pub const fn is_asked_for(self) -> bool {
        match self {
            Self::Facts | Self::Texts => true,
            Self::Files
            | Self::Packages
            | Self::Interfaces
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
            Self::Bindings(_) => PackKind::Bindings,
            Self::Observations(_) => PackKind::Observations,
            Self::Gaps(_) => PackKind::Gaps,
            Self::Texts(_) => PackKind::Texts,
        }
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
            PackKind::Bindings => PackRows::Bindings(read(rows)?),
            PackKind::Observations => PackRows::Observations(read(rows)?),
            PackKind::Gaps => PackRows::Gaps(read(rows)?),
            PackKind::Texts => PackRows::Texts(read(rows)?),
        };
        if let PackRows::Files(files) = &rows
            && !files.is_sorted_by(|one, next| one.path < next.path)
        {
            return Err(PackError::Order);
        }
        let pack = Self {
            place: head.place,
            rows,
        };
        if pack.encode()? != text {
            return Err(PackError::NotCanonical);
        }
        Ok(pack)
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
