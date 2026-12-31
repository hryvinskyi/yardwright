//! The fields of a SCIP index that are read. All others are skipped, the texts of documentation among
//! them.

use std::io::Read;

use prost::Message;
use prost::encoding::{DecodeContext, decode_key, skip_field};
use sha2::Digest as _;
use sha2::Sha256;
use yw_code_model::digest::Digest;
use yw_code_model::place::{Encoding, Lines, Span};

use crate::error::Result;
use crate::mismatch::Mismatch;

/// The largest index that is read, in bytes.
pub(super) const MOST_BYTES: u64 = 512 * 1024 * 1024;

/// The largest part of an index: what it says of one file.
const MOST_PART_BYTES: u64 = 16 * 1024 * 1024;

/// The most places that an index says something of in one file. A place takes far more memory than it
/// takes bytes in the index.
const MOST_OCCURRENCES: usize = 1_000_000;

/// The longest name of a symbol, in bytes.
const MOST_SYMBOL_BYTES: usize = 16 * 1024;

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

type Found<T> = std::result::Result<T, Nowhere>;

/// What the columns of a document are counted in.
#[derive(Debug, Clone, Copy)]
pub(super) enum Units {
    Known(Encoding),
    /// Nobody says it. Where everything before a place is ASCII, that makes no difference.
    Unknown,
}

/// Why an occurrence stands nowhere.
pub(super) enum Nowhere {
    /// The text has no such place.
    Missing,
    /// It depends on what the columns are counted in.
    Uncertain,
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

impl Units {
    /// What a program counts in that does not say so in its index. Those that are written over the
    /// strings of JavaScript count in units of UTF-16.
    fn of_program(name: &str) -> Self {
        match name {
            "scip-typescript" | "scip-python" => Self::Known(Encoding::Utf16),
            "rust-analyzer" => Self::Known(Encoding::Utf8),
            _ => Self::Unknown,
        }
    }

    fn offset(self, lines: &Lines<'_>, line: u32, column: u32) -> Found<u32> {
        match self {
            Self::Known(encoding) => {
                let offset = lines.offset_in(line, column, encoding);
                offset.ok_or(Nowhere::Missing)
            }
            Self::Unknown => {
                let start = lines.offset_in(line, 0, Encoding::Utf8);
                let start = start.ok_or(Nowhere::Missing)?;
                let offset = start.checked_add(column).ok_or(Nowhere::Missing)?;
                let is_plain = lines.is_ascii(Span { start, end: offset });
                match lines.offset_in(line, column, Encoding::Utf8) {
                    Some(offset) if is_plain => Ok(offset),
                    Some(_) => Err(Nowhere::Uncertain),
                    None => Err(Nowhere::Missing),
                }
            }
        }
    }
}

impl Document {
    /// What its columns are counted in, by its own word or else by the program that wrote it.
    pub(super) fn units(&self, program: &str) -> Units {
        match self.encoding {
            1 => Units::Known(Encoding::Utf8),
            2 => Units::Known(Encoding::Utf16),
            3 => Units::Known(Encoding::Utf32),
            0 => Units::of_program(program),
            _ => Units::Unknown,
        }
    }
}

impl Occurrence {
    pub(super) const fn is_definition(&self) -> bool {
        self.roles & DEFINITION != 0
    }

    pub(super) const fn has_common_name(&self) -> bool {
        self.symbol.len() <= MOST_SYMBOL_BYTES
    }

    /// The line that it says it begins at, counted from one.
    pub(super) fn line(&self) -> i64 {
        self.ends().map_or(0, |((line, _), _)| i64::from(line) + 1)
    }

    /// Where it stands in the text.
    pub(super) fn span(&self, lines: &Lines<'_>, units: Units) -> Found<Span> {
        let (from, to) = self.ends().ok_or(Nowhere::Missing)?;
        let offset = |(line, column)| {
            let number = |number| u32::try_from(number).map_err(|_| Nowhere::Missing);
            units.offset(lines, number(line)?, number(column)?)
        };
        let (start, end) = (offset(from)?, offset(to)?);
        if start > end {
            return Err(Nowhere::Missing);
        }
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
        let size = self.number()?.ok_or(Mismatch::Broken)?;
        if key & 7 != BYTES {
            return Err(Mismatch::Broken.into());
        }
        if size > MOST_PART_BYTES {
            return Err(Mismatch::TooMuch("what the index says of one file").into());
        }
        // No more memory is taken than there are bytes, whatever the number says.
        let mut bytes = Vec::new();
        self.input.by_ref().take(size).read_to_end(&mut bytes)?;
        if u64::try_from(bytes.len()) != Ok(size) {
            return Err(Mismatch::Broken.into());
        }
        self.digester.update(&bytes);
        Ok(Some(match key >> 3 {
            1 => Part::Metadata(decoded(&bytes)?),
            2 => {
                if number_of_occurrences(&bytes)? > MOST_OCCURRENCES {
                    return Err(Mismatch::TooMuch("the places of one file").into());
                }
                Part::Document(decoded(&bytes)?)
            }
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
                    Err(Mismatch::Broken.into())
                };
            }
            self.digester.update(byte);
            let [byte] = byte;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(Some(value));
            }
        }
        Err(Mismatch::Broken.into())
    }
}

/// How many occurrences a document holds, found without making one.
fn number_of_occurrences(mut document: &[u8]) -> Result<usize> {
    const OCCURRENCE: u32 = 2;
    let mut count = 0;
    while !document.is_empty() {
        let broken = |_| Mismatch::Broken;
        let (field, form) = decode_key(&mut document).map_err(broken)?;
        skip_field(form, field, &mut document, DecodeContext::default()).map_err(broken)?;
        count += usize::from(field == OCCURRENCE);
    }
    Ok(count)
}

fn decoded<M: Message + Default>(bytes: &[u8]) -> Result<M> {
    Ok(M::decode(bytes).map_err(|_| Mismatch::Broken)?)
}
