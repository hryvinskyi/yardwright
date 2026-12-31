//! From offsets to lines and columns, and back.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{Place, Site, Span};

/// What a program outside counts the columns of a line in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Encoding {
    /// Bytes of UTF-8.
    Utf8,
    /// Units of UTF-16.
    Utf16,
    /// Characters.
    Utf32,
}

/// The text is longer than an offset can say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a text is at most {} bytes long", u32::MAX)]
pub struct TextTooLong;

/// Why a list of lengths is not that of the lines of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum LineStartsError {
    /// There is no line.
    #[error("a text has at least one line")]
    NoLine,
    /// A line before the last has no byte, not even the one that ends it.
    #[error("only the last line can have no byte")]
    EmptyLine,
    /// The lines together are longer than an offset can say.
    #[error("the lines are longer than a text can be")]
    TooLong,
}

/// Where the lines of a text start, and how long the text is. This is what is kept of a text to turn
/// a line and a column into an offset. In JSON it is the length of each line with its end.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Vec<u32>", into = "Vec<u32>")]
pub struct LineStarts {
    /// The offset of the first byte of each line. There is always a first line.
    starts: Vec<u32>,
    /// The length of the text.
    length: u32,
}

/// A text with the starts of its lines. A line ends at `\n`, and a `\r` before that belongs to the
/// end.
#[derive(Debug, Clone)]
pub struct Lines<'a> {
    text: &'a [u8],
    starts: LineStarts,
}

/// Those of a text without a byte, which has one line.
impl Default for LineStarts {
    fn default() -> Self {
        Self {
            starts: vec![0],
            length: 0,
        }
    }
}

impl LineStarts {
    /// The length of the text in bytes.
    pub const fn length(&self) -> u32 {
        self.length
    }

    /// The place of an offset; none behind the end of the text.
    pub fn place(&self, offset: u32) -> Option<Place> {
        if offset > self.length {
            return None;
        }
        let line = self.starts.partition_point(|start| *start <= offset);
        let start = self.starts.get(line.checked_sub(1)?)?;
        Some(Place {
            line: u32::try_from(line).ok()?,
            column: (offset - start).checked_add(1)?,
        })
    }

    /// The offset of a place; none when the text has no such line or the line no such column.
    ///
    /// Without the text it is not known where a character starts: a column inside one gives the
    /// offset inside it.
    pub fn offset(&self, place: Place) -> Option<u32> {
        let (start, end) = self.line(place.line.checked_sub(1)?)?;
        let offset = start.checked_add(place.column.checked_sub(1)?)?;
        (offset <= end).then_some(offset)
    }

    /// Where a line, counted from zero, starts and where its `\n` stands, or the end of the text.
    fn line(&self, line: u32) -> Option<(u32, u32)> {
        let line = usize::try_from(line).ok()?;
        let start = *self.starts.get(line)?;
        let end = self
            .starts
            .get(line.checked_add(1)?)
            .map_or(self.length, |next| next.saturating_sub(1));
        Some((start, end))
    }
}

impl From<LineStarts> for Vec<u32> {
    fn from(lines: LineStarts) -> Self {
        let ends = lines.starts.iter().skip(1).chain([&lines.length]);
        lines
            .starts
            .iter()
            .zip(ends)
            .map(|(start, end)| end.saturating_sub(*start))
            .collect()
    }
}

impl TryFrom<Vec<u32>> for LineStarts {
    type Error = LineStartsError;

    fn try_from(lengths: Vec<u32>) -> Result<Self, Self::Error> {
        let (_, ended) = lengths.split_last().ok_or(LineStartsError::NoLine)?;
        if ended.contains(&0) {
            return Err(LineStartsError::EmptyLine);
        }
        let mut starts = Vec::with_capacity(lengths.len());
        let mut end: u32 = 0;
        for length in &lengths {
            starts.push(end);
            end = end.checked_add(*length).ok_or(LineStartsError::TooLong)?;
        }
        Ok(Self {
            starts,
            length: end,
        })
    }
}

impl<'a> Lines<'a> {
    /// Finds the lines of a text.
    ///
    /// # Errors
    /// [`TextTooLong`] when an offset cannot name every byte of it.
    pub fn of(text: &'a [u8]) -> Result<Self, TextTooLong> {
        let length = u32::try_from(text.len()).map_err(|_| TextTooLong)?;
        let starts = std::iter::once(0)
            .chain(
                (1..=length)
                    .zip(text)
                    .filter(|(_, byte)| **byte == b'\n')
                    .map(|(next, _)| next),
            )
            .collect();
        Ok(Self {
            text,
            starts: LineStarts { starts, length },
        })
    }

    /// Where the lines start, without the text.
    pub const fn starts(&self) -> &LineStarts {
        &self.starts
    }

    /// The place of an offset; none behind the end of the text, inside a character or between the
    /// two characters that end a line.
    pub fn place(&self, offset: u32) -> Option<Place> {
        let place = self.starts.place(offset)?;
        let (start, content) = self.content(place.line.checked_sub(1)?)?;
        starts_character(content, offset.checked_sub(start)?).then_some(place)
    }

    /// The bytes of a span with the place where they start; none when the text has no such bytes or
    /// they start at no place.
    pub fn site(&self, span: Span) -> Option<Site> {
        if span.start > span.end || span.end > self.starts.length {
            return None;
        }
        let place = self.place(span.start)?;
        Some(Site { span, place })
    }

    /// The offset of a place; none when the text has no such line, the line no such column, or the
    /// column is inside a character.
    pub fn offset(&self, place: Place) -> Option<u32> {
        self.offset_in(
            place.line.checked_sub(1)?,
            place.column.checked_sub(1)?,
            Encoding::Utf8,
        )
    }

    /// The offset of a line and a column that are both counted from zero, as SCIP and the protocol
    /// of language servers do it, with the column in this encoding. None where there is no such
    /// place, and none in a line that is not UTF-8 when the column has to be counted out.
    pub fn offset_in(&self, line: u32, column: u32, encoding: Encoding) -> Option<u32> {
        let (start, content) = self.content(line)?;
        let within = match encoding {
            Encoding::Utf8 => starts_character(content, column).then_some(column)?,
            Encoding::Utf16 => counted(content, column, char::len_utf16)?,
            Encoding::Utf32 => counted(content, column, |_| 1)?,
        };
        start.checked_add(within)
    }

    /// Whether a part of the text is there and holds only characters of one byte, which every encoding
    /// counts alike.
    pub fn is_ascii(&self, span: Span) -> bool {
        let part = usize::try_from(span.start)
            .ok()
            .zip(usize::try_from(span.end).ok())
            .and_then(|(start, end)| self.text.get(start..end));
        part.is_some_and(<[u8]>::is_ascii)
    }

    /// Where a line, counted from zero, starts, and its bytes without its end.
    fn content(&self, line: u32) -> Option<(u32, &'a [u8])> {
        let (start, end) = self.starts.line(line)?;
        let (from, to) = (usize::try_from(start).ok()?, usize::try_from(end).ok()?);
        let bytes = self.text.get(from..to)?;
        let ended = self.text.get(to).is_some();
        let content = bytes.strip_suffix(b"\r").filter(|_| ended).unwrap_or(bytes);
        Some((start, content))
    }
}

/// Whether a character of the line starts at this byte, or the line ends there.
fn starts_character(content: &[u8], at: u32) -> bool {
    usize::try_from(at).is_ok_and(|at| match content.get(at) {
        // The bytes of a character after its first are `10xxxxxx`.
        Some(byte) => byte & 0b1100_0000 != 0b1000_0000,
        None => at == content.len(),
    })
}

/// How many bytes of the line stand before a column that is counted in units of its characters.
fn counted(content: &[u8], column: u32, units: impl Fn(char) -> usize) -> Option<u32> {
    let text = std::str::from_utf8(content).ok()?;
    let column = usize::try_from(column).ok()?;
    let mut before = 0;
    for (at, character) in text.char_indices() {
        if before == column {
            return u32::try_from(at).ok();
        }
        before += units(character);
    }
    if before == column {
        return u32::try_from(text.len()).ok();
    }
    None
}
