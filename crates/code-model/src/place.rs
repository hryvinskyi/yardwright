//! Where something stands in a text: offsets in bytes, and lines and columns.

mod lines;
#[cfg(test)]
mod lines_tests;

pub use lines::{Encoding, LineStarts, LineStartsError, Lines, TextTooLong};

use serde::{Deserialize, Serialize};

/// A run of bytes of a text. The end is exclusive.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Span {
    /// The offset of the first byte.
    pub start: u32,
    /// The offset after the last byte.
    pub end: u32,
}

impl Span {
    /// Whether the byte at `offset` lies in it.
    pub const fn contains(self, offset: u32) -> bool {
        self.start <= offset && offset < self.end
    }

    /// Whether all of `other` lies in it.
    pub const fn holds(self, other: Self) -> bool {
        self.start <= other.start && other.end <= self.end
    }

    /// How many bytes it has; none when its ends are the wrong way round.
    pub const fn len(self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    /// Whether it has no byte.
    pub const fn is_empty(self) -> bool {
        self.len() == 0
    }
}

/// A line and a column, both counted from one. The column counts bytes of UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Place {
    /// The line, from one.
    pub line: u32,
    /// The column in bytes, from one.
    pub column: u32,
}

/// A run of bytes and the place where it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Site {
    /// The bytes.
    pub span: Span,
    /// The place of the first byte.
    pub place: Place,
}
