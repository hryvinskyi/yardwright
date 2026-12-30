//! The text of a file, and where the nodes of its tree stand in it.

use tree_sitter::Node;
use yw_code_model::gaps::GapReason;
use yw_code_model::place::{LineStarts, Lines, Site, Span};

use super::limits::{MOST_FILE_BYTES, is_name};

/// The text of a file.
#[derive(Debug, Clone)]
pub struct Source<'s> {
    text: &'s str,
    lines: Lines<'s>,
}

/// Why nothing can be said of what a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unread {
    /// The reason.
    pub reason: GapReason,
    /// What more is to be said of it.
    pub detail: &'static str,
}

impl Unread {
    /// A budget ended before the file was read whole.
    pub const STOPPED: Self = Self {
        reason: GapReason::GrammarError,
        detail: "the limit of time ended the reading of the file",
    };
}

impl<'s> Source<'s> {
    /// The text of these bytes with the places of its lines.
    ///
    /// # Errors
    /// [`Unread`] when the bytes are no text, or more than is read of one file.
    pub fn read(bytes: &'s [u8], lines: Lines<'s>) -> Result<Self, Unread> {
        if bytes.len() > MOST_FILE_BYTES {
            return Err(Unread {
                reason: GapReason::FileTooLarge,
                detail: "a file is read up to a size of 2 MiB",
            });
        }
        let broken = |detail| Unread {
            reason: GapReason::GrammarError,
            detail,
        };
        let text = std::str::from_utf8(bytes).map_err(|_| broken("the file is not UTF-8"))?;
        if text.contains('\0') {
            return Err(broken("the file holds a zero byte, as no text does"));
        }
        Ok(Self { text, lines })
    }

    /// All of the text.
    pub const fn all(&self) -> &'s str {
        self.text
    }

    /// Where the lines start.
    pub const fn lines(&self) -> &LineStarts {
        self.lines.starts()
    }

    /// The text of a node.
    pub fn text(&self, node: Node<'_>) -> &'s str {
        self.text.get(node.byte_range()).unwrap_or_default()
    }

    /// The text of a node as a name; none when it is longer than a name among the facts may be, or
    /// empty as that of a node which the parser added.
    pub fn name(&self, node: Node<'_>) -> Option<&'s str> {
        Some(self.text(node)).filter(|name| is_name(name))
    }

    /// The bytes of a node.
    pub fn span(&self, node: Node<'_>) -> Span {
        self.between(node.start_byte(), node.end_byte())
    }

    /// The bytes from one offset to another.
    pub fn between(&self, start: usize, end: usize) -> Span {
        // An offset into a text whose lines are known fits.
        let offset = |at: usize| u32::try_from(at).unwrap_or(self.lines().length());
        Span {
            start: offset(start),
            end: offset(end),
        }
    }

    /// Bytes with their line and column; none when no character starts there.
    pub fn site(&self, span: Span) -> Option<Site> {
        self.lines.site(span)
    }
}
