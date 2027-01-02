//! Changes of a text as the pieces of it that become others.

use std::ops::Range;

use crate::lines::{Numbers, hunks};
use crate::place::Span;

/// What stands in place of a piece of a text. An empty piece is a place where something comes between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub at: Span,
    pub text: String,
}

/// `text` with the `changes`, which stand in their order and apart from each other. One that does not, or
/// that is of another text, changes nothing.
pub fn replaced(text: &str, changes: &[Replacement]) -> String {
    let mut whole = String::with_capacity(text.len());
    let mut from = 0;
    for Replacement { at, text: new } in changes {
        let Some(before) = text
            .get(from..at.start)
            .filter(|_| text.is_char_boundary(at.end))
        else {
            continue;
        };
        whole.push_str(before);
        whole.push_str(new);
        from = at.end;
    }
    whole.push_str(text.get(from..).unwrap_or_default());
    whole
}

/// Where in the text before the `changes` that stood which stands `at` in the text with them. An end inside of
/// what a change brought is the end of what the change took.
pub fn place_before(changes: &[Replacement], at: Span) -> Span {
    let before = |place: usize| {
        // Where the pieces that no change took go on, in the text before the changes and in the new one.
        let (mut old, mut new) = (0, 0);
        for change in changes {
            let begins = new + change.at.start.saturating_sub(old);
            if place <= begins {
                break;
            }
            (old, new) = (change.at.end, begins + change.text.len());
        }
        old + place.saturating_sub(new)
    };
    Span::new(before(at.start), before(at.end))
}

/// What makes `new` of `text`: whole lines in place of whole lines. What both have stays as it is.
pub fn changes_to(text: &str, new: &str) -> Vec<Replacement> {
    let mut numbers = Numbers::default();
    let (was, is) = (Lines::of(text, &mut numbers), Lines::of(new, &mut numbers));
    let hunks = hunks(&was.said, &is.said).into_iter();
    let changes = hunks.map(|hunk| Replacement {
        at: was.span(&hunk.old),
        text: is.span(&hunk.new).of(new).to_owned(),
    });
    changes.collect()
}

/// The lines of a text, with their ends.
struct Lines {
    /// Where each begins, and the end of the text.
    starts: Vec<usize>,
    said: Vec<usize>,
}

impl Lines {
    fn of<'t>(text: &'t str, numbers: &mut Numbers<'t>) -> Self {
        let mut starts = vec![0];
        let mut said = Vec::new();
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            at += line.len();
            starts.push(at);
            said.push(numbers.of(line));
        }
        Self { starts, said }
    }

    fn span(&self, lines: &Range<usize>) -> Span {
        let start = |line: usize| self.starts.get(line).copied().unwrap_or_default();
        Span::new(start(lines.start), start(lines.end))
    }
}

#[cfg(test)]
#[path = "change_tests.rs"]
mod tests;
