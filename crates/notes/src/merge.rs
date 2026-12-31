//! Two changes of one text put together, paragraph by paragraph.

mod body;
mod front;
mod pieces;

use crate::change::{Replacement, replaced};
use crate::front::front_of;
use crate::note::Note;
use crate::place::Span;
use crate::region::Marks;

/// What another change of a text comes to on the text that stands now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Merged {
    /// What becomes others in the current text, in their order.
    pub changes: Vec<Replacement>,
    /// What both changed, each in its own way. The current text stays there.
    pub conflicts: Vec<Conflict>,
}

/// One piece in three texts, empty in one that has it not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conflict {
    pub base: Span,
    pub current: Span,
    pub other: Span,
}

/// Puts the way from `base` to `other` onto `current`, which came from `base` too.
///
/// Changes of different paragraphs, headings or keys of the metadata go together. Of one that both changed,
/// the current text stays, unless both made the same of it. What both put into one place stands there twice,
/// the current text first. How lines end is no change.
pub fn merged(marks: &Marks<'_>, base: &str, current: &str, other: &str) -> Merged {
    let read = |text| Text {
        text,
        note: Note::read(text, marks),
    };
    let (base, current, other) = (read(base), read(current), read(other));
    let mut merged = Merged::default();
    let has_front = front::merge(&base, &current, &other, &mut merged);
    body::merge(&base, &current, &other, &mut merged);
    // A rule that comes to stand first would begin metadata, and a later one would end them.
    if !has_front
        && front_of(&replaced(current.text, &merged.changes))
            .0
            .is_some()
    {
        let empty = Replacement {
            at: Span::empty(current.head()),
            text: current.line_end().to_owned(),
        };
        merged.changes.insert(0, empty);
    }
    merged
}

/// A text and what it consists of.
struct Text<'t> {
    text: &'t str,
    note: Note,
}

impl<'t> Text<'t> {
    /// Where the text begins.
    fn head(&self) -> usize {
        if self.text.starts_with('\u{feff}') {
            '\u{feff}'.len_utf8()
        } else {
            0
        }
    }

    /// Where the text begins that is no metadata.
    fn body(&self) -> usize {
        let front = self.note.front.as_ref();
        front.map_or(self.head(), |front| front.span.end)
    }

    /// How its lines end.
    fn line_end(&self) -> &'static str {
        let first = self.text.split_inclusive('\n').next();
        if first.is_some_and(|line| line.ends_with("\r\n")) {
            "\r\n"
        } else {
            "\n"
        }
    }
}

/// A line without its end.
fn bare(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
