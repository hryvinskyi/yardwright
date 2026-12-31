//! Where something stands in a text.

use std::ops::Range;

/// A piece of a text, in bytes. Its ends are ends of characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub(crate) const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub(crate) const fn empty(at: usize) -> Self {
        Self::new(at, at)
    }

    /// What stands there; nothing where `text` is another one than that it was found in.
    pub fn of(self, text: &str) -> &str {
        text.get(self.start..self.end).unwrap_or_default()
    }

    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }

    /// Whether `other` lies in it.
    pub const fn holds(self, other: Self) -> bool {
        self.start <= other.start && other.end <= self.end
    }
}

impl From<Range<usize>> for Span {
    fn from(range: Range<usize>) -> Self {
        Self::new(range.start, range.end)
    }
}

/// A place as an editor names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    /// The line, the first being 0.
    pub line: usize,
    /// How many UTF-16 units of the line stand before it.
    pub column: usize,
}

/// The places of a text in bytes, in UTF-16 units and in lines, each told by the others.
#[derive(Debug)]
pub struct Places<'t> {
    text: &'t str,
    /// Where each line begins, in bytes and in UTF-16 units.
    lines: Vec<(usize, usize)>,
}

impl<'t> Places<'t> {
    pub fn of(text: &'t str) -> Self {
        let mut lines = vec![(0, 0)];
        let mut units = 0;
        for (at, character) in text.char_indices() {
            units += character.len_utf16();
            if character == '\n' {
                lines.push((at + 1, units));
            }
        }
        Self { text, lines }
    }

    /// The line and the column of a place in bytes; nothing for one inside a character or behind the text.
    pub fn position(&self, byte: usize) -> Option<Position> {
        let (line, (start, _)) = self.line_with(|&(start, _)| start <= byte)?;
        Some(Position {
            line,
            column: units_in(self.text.get(start..byte)?),
        })
    }

    /// A place in bytes as UTF-16 units; nothing for one inside a character or behind the text.
    pub fn utf16(&self, byte: usize) -> Option<usize> {
        let (_, (start, units)) = self.line_with(|&(start, _)| start <= byte)?;
        Some(units + units_in(self.text.get(start..byte)?))
    }

    /// A place in UTF-16 units as bytes; nothing for one inside a character or behind the text.
    pub fn byte(&self, utf16: usize) -> Option<usize> {
        let (_, (start, units)) = self.line_with(|&(_, units)| units <= utf16)?;
        self.behind(start, utf16 - units)
    }

    /// The place in bytes of a line and a column; nothing for one that the text does not have.
    pub fn byte_at(&self, position: Position) -> Option<usize> {
        let (start, _) = *self.lines.get(position.line)?;
        let byte = self.behind(start, position.column)?;
        let is_in_line = self
            .lines
            .get(position.line + 1)
            .is_none_or(|&(next, _)| byte < next);
        is_in_line.then_some(byte)
    }

    /// The last line for which `is_before` holds.
    fn line_with(
        &self,
        is_before: impl Fn(&(usize, usize)) -> bool,
    ) -> Option<(usize, (usize, usize))> {
        let line = self.lines.partition_point(is_before).checked_sub(1)?;
        Some((line, *self.lines.get(line)?))
    }

    /// The byte that stands `units` of UTF-16 behind the byte `start`.
    fn behind(&self, start: usize, units: usize) -> Option<usize> {
        let mut left = units;
        for (at, character) in self.text.get(start..)?.char_indices() {
            if left == 0 {
                return Some(start + at);
            }
            left = left.checked_sub(character.len_utf16())?;
        }
        (left == 0).then_some(self.text.len())
    }
}

fn units_in(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_the_same_one_in_bytes_in_utf16_and_as_line_and_column() {
        let text = "Ґрунт 𝒳\r\nкава ☕\n\n";
        let places = Places::of(text);
        let ends = (0..=text.len()).filter(|&byte| text.is_char_boundary(byte));
        for byte in ends {
            let units = places.utf16(byte).unwrap();
            assert_eq!(units, text[..byte].encode_utf16().count());
            assert_eq!(places.byte(units), Some(byte));
            let position = places.position(byte).unwrap();
            assert_eq!(position.line, text[..byte].matches('\n').count());
            assert_eq!(places.byte_at(position), Some(byte));
        }
    }

    #[test]
    fn a_place_that_the_text_does_not_have_is_none() {
        let places = Places::of("Ґ𝒳\nб");
        for inside in [1, 3, 8, 100] {
            assert_eq!(places.utf16(inside), None, "{inside}");
            assert_eq!(places.position(inside), None, "{inside}");
        }
        for inside in [2, 100] {
            assert_eq!(places.byte(inside), None, "{inside}");
        }
        for (line, column) in [(0, 2), (0, 4), (1, 2), (2, 0)] {
            let position = Position { line, column };
            assert_eq!(places.byte_at(position), None, "{position:?}");
        }
    }
}
