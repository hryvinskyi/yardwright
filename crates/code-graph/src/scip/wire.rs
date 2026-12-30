//! The fields of a SCIP index that are read. All others are skipped, the texts of documentation among
//! them.

use std::io::Read;

use prost::Message;
use sha2::Digest as _;
use sha2::Sha256;
use yw_code_model::digest::Digest;
use yw_code_model::place::{Encoding, Lines, Span};

use crate::error::{Error, Result};

/// The largest part of an index: what it says of one file.
const MOST_PART_BYTES: u64 = 16 * 1024 * 1024;

/// The role by which an occurrence is the definition of its symbol.
const DEFINITION: i32 = 1;

#[derive(Message)]
pub(super) struct Metadata {
    #[prost(message, optional, tag = "2")]
    pub(super) tool: Option<Tool>,
    #[prost(string, tag = "3")]
    pub(super) root: String,
}

#[derive(Message)]
pub(super) struct Tool {
    #[prost(string, tag = "1")]
    pub(super) name: String,
    #[prost(string, tag = "2")]
    pub(super) version: String,
}

#[derive(Message)]
pub(super) struct Document {
    #[prost(string, tag = "1")]
    pub(super) path: String,
    #[prost(message, repeated, tag = "2")]
    pub(super) occurrences: Vec<Occurrence>,
    #[prost(int32, tag = "6")]
    encoding: i32,
}

/// A symbol at a place. An older program says the place as `range`, a newer one in one of the other two
/// fields.
#[derive(Message)]
pub(super) struct Occurrence {
    #[prost(int32, repeated, tag = "1")]
    range: Vec<i32>,
    #[prost(string, tag = "2")]
    pub(super) symbol: String,
    #[prost(int32, tag = "3")]
    roles: i32,
    #[prost(message, optional, tag = "8")]
    single: Option<SingleLine>,
    #[prost(message, optional, tag = "9")]
    multi: Option<MultiLine>,
}

#[derive(Message)]
struct SingleLine {
    #[prost(int32, tag = "1")]
    line: i32,
    #[prost(int32, tag = "2")]
    start: i32,
    #[prost(int32, tag = "3")]
    end: i32,
}

#[derive(Message)]
struct MultiLine {
    #[prost(int32, tag = "1")]
    start_line: i32,
    #[prost(int32, tag = "2")]
    start: i32,
    #[prost(int32, tag = "3")]
    end_line: i32,
    #[prost(int32, tag = "4")]
    end: i32,
}

/// One part of an index.
pub(super) enum Part {
    Metadata(Metadata),
    Document(Document),
    /// A part that says nothing of a file here.
    Other,
}

/// Reads the parts of an index one after the other, so that it is never whole in memory.
pub(super) struct Parts<R> {
    input: R,
    digester: Sha256,
}

impl Document {
    /// What its columns are counted in.
    pub(super) fn encoding(&self) -> Result<Encoding> {
        match self.encoding {
            1 => Ok(Encoding::Utf8),
            2 => Ok(Encoding::Utf16),
            3 => Ok(Encoding::Utf32),
            _ => Err(Error::Artifact),
        }
    }
}

impl Occurrence {
    pub(super) const fn is_definition(&self) -> bool {
        self.roles & DEFINITION != 0
    }

    /// Where it stands in the text.
    pub(super) fn span(&self, lines: &Lines<'_>, encoding: Encoding) -> Result<Span> {
        let (from, to) = self.ends().ok_or(Error::Artifact)?;
        let offset = |(line, column)| {
            let (line, column) = (u32::try_from(line).ok()?, u32::try_from(column).ok()?);
            lines.offset_in(line, column, encoding)
        };
        let span = offset(from).zip(offset(to));
        let (start, end) = span
            .filter(|(start, end)| start <= end)
            .ok_or(Error::Artifact)?;
        Ok(Span { start, end })
    }

    /// The line and the column of its start and of its end.
    fn ends(&self) -> Option<((i32, i32), (i32, i32))> {
        if let Some(SingleLine { line, start, end }) = self.single {
            return Some(((line, start), (line, end)));
        }
        if let Some(multi) = &self.multi {
            return Some(((multi.start_line, multi.start), (multi.end_line, multi.end)));
        }
        match *self.range.as_slice() {
            [line, start, end] => Some(((line, start), (line, end))),
            [first, start, last, end] => Some(((first, start), (last, end))),
            _ => None,
        }
    }
}

impl<R: Read> Parts<R> {
    pub(super) fn new(input: R) -> Self {
        Self {
            input,
            digester: Sha256::new(),
        }
    }

    /// The next part; none at the end.
    pub(super) fn next(&mut self) -> Result<Option<Part>> {
        // Of the two numbers before a part the lower bits of the first say that bytes follow, and the
        // second one says how many.
        const BYTES: u64 = 2;
        let Some(key) = self.number()? else {
            return Ok(None);
        };
        let size = self.number()?.ok_or(Error::Artifact)?;
        if key & 7 != BYTES || size > MOST_PART_BYTES {
            return Err(Error::Artifact);
        }
        let mut bytes = vec![0; usize::try_from(size).map_err(|_| Error::Artifact)?];
        self.input.read_exact(&mut bytes)?;
        self.digester.update(&bytes);
        Ok(Some(match key >> 3 {
            1 => Part::Metadata(decoded(&bytes)?),
            2 => Part::Document(decoded(&bytes)?),
            _ => Part::Other,
        }))
    }

    /// The digest of everything that was read.
    pub(super) fn digest(self) -> Digest {
        Digest::from_bytes(self.digester.finalize().into())
    }

    /// The next number, written with seven bits in a byte; none at the end.
    fn number(&mut self) -> Result<Option<u64>> {
        let mut value = 0;
        for shift in (0..63).step_by(7) {
            let mut byte = [0];
            if self.input.read(&mut byte)? == 0 {
                return if shift == 0 {
                    Ok(None)
                } else {
                    Err(Error::Artifact)
                };
            }
            self.digester.update(byte);
            let [byte] = byte;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(Some(value));
            }
        }
        Err(Error::Artifact)
    }
}

fn decoded<M: Message + Default>(bytes: &[u8]) -> Result<M> {
    M::decode(bytes).map_err(|_| Error::Artifact)
}
