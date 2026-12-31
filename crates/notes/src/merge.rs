//! Two changes of one text put together, paragraph by paragraph.

mod body;
mod front;
mod pieces;

use std::mem::take;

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
/// Changes of different paragraphs, headings or keys of the metadata go together, and so do changes of the
/// empty lines between them. How lines end is no change.
///
/// Of a piece that both changed, the current text stays, unless both made the same of it. The name that one
/// of them gave to a block is a change of that block if the other one has it no more.
///
/// Both can put something into one place. What they have in common stands there once, up to where each goes on
/// in words of its own; from there on it is all of the current text and then all of the other one. What goes on
/// the list above comes first and then the names of the block above; what stands under a new heading comes last,
/// the deeper headings before the higher ones.
///
/// An empty line is added where two pieces would become one without it, and at the head where a rule would
/// begin metadata. Where a piece would still become something else than it is in either text, as indented code
/// below a list does, all that either side changed behind the metadata is one conflict.
pub fn merged(marks: &Marks<'_>, base: &str, current: &str, other: &str) -> Merged {
    let read = |text| Text {
        text,
        note: Note::read(text, marks),
    };
    let (base, current, other) = (read(base), read(current), read(other));
    let mut front = Merged::default();
    let has_front = front::merge(&base, &current, &other, &mut front);
    let mut body = body::merge(&base, &current, &other);
    let with_body = |changes: Vec<Replacement>, conflicts: Vec<Conflict>| {
        let mut merged = front.clone();
        merged.changes.extend(changes);
        merged.conflicts.extend(conflicts);
        merged
    };
    let mut merged = with_body(take(&mut body.changes), take(&mut body.conflicts));
    let mut text = replaced(current.text, &merged.changes);
    // A rule that comes to stand first would begin metadata, and a later one would end them.
    if !has_front && front_of(&text).0.is_some() {
        let empty = Replacement {
            at: Span::empty(current.head()),
            text: current.line_end().to_owned(),
        };
        merged.changes.insert(0, empty);
        text = replaced(current.text, &merged.changes);
    }
    if body.is_in(|| read(&text)) {
        merged
    } else {
        with_body(Vec::new(), vec![body.whole])
    }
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
