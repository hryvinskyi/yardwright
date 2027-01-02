//! What has to be replaced in one text to have another one.
//!
//! The pieces are small, down to single words: what somebody wrote meanwhile stays where it belongs only when
//! the words around it stay.

use std::collections::HashMap;
use std::ops::Range;

use similar::{Algorithm, DiffOp, capture_diff_slices};

use crate::text::Put;

/// Of how many pieces a changed place may consist to be compared word by word. A larger one is replaced as a
/// whole: the comparison takes time by the square of them.
const MOST_WORDS: usize = 4000;

/// The pieces of `old` that are not in `new`, and what is in their place there.
pub(crate) fn between(old: &str, new: &str) -> Vec<Put> {
    let (old_lines, new_lines) = (Pieces::lines(old), Pieces::lines(new));
    let mut puts = Vec::new();
    for (was, is) in changed(&old_lines, &new_lines) {
        let words = [old.get(was.clone()), new.get(is.clone())];
        let [was_text, is_text] = words.map(Option::unwrap_or_default);
        let (was_words, is_words) = (Pieces::words(was_text), Pieces::words(is_text));
        if was_words.len().max(is_words.len()) > MOST_WORDS {
            puts.push(Put {
                at: was,
                text: is_text.to_owned(),
            });
            continue;
        }
        for (at, words) in changed(&was_words, &is_words) {
            puts.push(Put {
                at: was.start + at.start..was.start + at.end,
                text: is_text.get(words).unwrap_or_default().to_owned(),
            });
        }
    }
    puts
}

/// A text cut into pieces.
struct Pieces<'t> {
    pieces: Vec<&'t str>,
    /// Where each one begins, and the end of the last.
    places: Vec<usize>,
}

impl<'t> Pieces<'t> {
    fn of(pieces: Vec<&'t str>) -> Self {
        let mut places = Vec::with_capacity(pieces.len() + 1);
        let mut end = 0;
        places.push(end);
        for piece in &pieces {
            end += piece.len();
            places.push(end);
        }
        Self { pieces, places }
    }

    fn lines(text: &'t str) -> Self {
        Self::of(text.split_inclusive('\n').collect())
    }

    /// Words, each row of spaces, and every other sign by itself.
    fn words(text: &'t str) -> Self {
        let mut pieces = Vec::new();
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let kind = Kind::of(first);
            let end = match kind {
                Kind::Sign => first.len_utf8(),
                Kind::Word | Kind::Space => rest
                    .find(|other| Kind::of(other) != kind)
                    .unwrap_or(rest.len()),
            };
            let (piece, left) = rest.split_at(end);
            pieces.push(piece);
            rest = left;
        }
        Self::of(pieces)
    }

    const fn len(&self) -> usize {
        self.pieces.len()
    }

    /// Where these pieces are in the text.
    fn place(&self, pieces: Range<usize>) -> Range<usize> {
        let at = |piece: usize| self.places.get(piece).copied().unwrap_or_default();
        at(pieces.start)..at(pieces.end)
    }

    /// A number for each piece, the same for the same words.
    fn numbered(&self, numbers: &mut HashMap<&'t str, usize>) -> Vec<usize> {
        let pieces = self.pieces.iter();
        pieces
            .map(|piece| {
                let next = numbers.len();
                *numbers.entry(piece).or_insert(next)
            })
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Space,
    Sign,
}

impl Kind {
    fn of(sign: char) -> Self {
        if sign.is_alphanumeric() {
            Self::Word
        } else if sign.is_whitespace() {
            Self::Space
        } else {
            Self::Sign
        }
    }
}

/// The places that differ, in the one text and in the other.
fn changed(old: &Pieces<'_>, new: &Pieces<'_>) -> Vec<(Range<usize>, Range<usize>)> {
    let mut numbers = HashMap::new();
    let (was, is) = (old.numbered(&mut numbers), new.numbered(&mut numbers));
    let steps = capture_diff_slices(Algorithm::Myers, &was, &is);
    let changed = steps
        .into_iter()
        .filter(|step| !matches!(step, DiffOp::Equal { .. }));
    changed
        .map(|step| (old.place(step.old_range()), new.place(step.new_range())))
        .collect()
}

#[cfg(test)]
mod tests;
