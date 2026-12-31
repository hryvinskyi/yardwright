//! How one sequence became another: which pieces of it are others.

use std::collections::HashMap;
use std::ops::Range;

use similar::{Algorithm, DiffOp, capture_diff_slices};

/// Numbers for words: the same words have the same one.
#[derive(Default)]
pub(crate) struct Numbers<'t>(HashMap<&'t str, usize>);

impl<'t> Numbers<'t> {
    pub(crate) fn of(&mut self, words: &'t str) -> usize {
        let next = self.0.len();
        *self.0.entry(words).or_insert(next)
    }
}

/// A piece of one sequence and what stands for it in the next one. One of them can be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hunk {
    pub(crate) old: Range<usize>,
    pub(crate) new: Range<usize>,
}

/// The pieces that are others, in their order, with something that is the same between any two.
pub(crate) fn hunks(old: &[usize], new: &[usize]) -> Vec<Hunk> {
    let mut hunks: Vec<Hunk> = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, old, new) {
        if matches!(op, DiffOp::Equal { .. }) {
            continue;
        }
        let (old, new) = (op.old_range(), op.new_range());
        match hunks.last_mut() {
            Some(last) if last.old.end == old.start && last.new.end == new.start => {
                last.old.end = old.end;
                last.new.end = new.end;
            }
            Some(_) | None => hunks.push(Hunk { old, new }),
        }
    }
    hunks
}

/// What stands in both sequences, by its places in each: `hunks` are all that is not, and `length` is that of
/// the old one.
pub(crate) fn same(hunks: &[Hunk], length: usize) -> impl Iterator<Item = (usize, usize)> {
    let mut at = (0, 0);
    let ends = hunks
        .iter()
        .map(|hunk| (hunk.old.start, hunk.old.end, hunk.new.end));
    ends.chain([(length, length, 0)])
        .flat_map(move |(end, next, next_new)| {
            let (old, new) = at;
            at = (next, next_new);
            (old..end).zip(new..)
        })
}

/// Moves what only came or only went to where it begins and ends well: with `a a b` in place of `a b` either
/// `a` can be the new one. Of several places it is the last, and the last of all where none is good.
pub(crate) fn settle(
    hunks: &mut [Hunk],
    old: &[usize],
    new: &[usize],
    is_good: impl Fn(&Hunk) -> bool,
) {
    let mut floor = 0;
    for at in 0..hunks.len() {
        let ceiling = hunks
            .get(at + 1)
            .map_or(old.len(), |next| next.old.start - 1);
        let Some(hunk) = hunks.get_mut(at) else {
            return;
        };
        if hunk.old.is_empty() || hunk.new.is_empty() {
            while hunk.old.start > floor && can_rise(hunk, old, new) {
                *hunk = moved(hunk, |line| line - 1);
            }
            let mut best = None;
            loop {
                if is_good(hunk) {
                    best = Some(hunk.clone());
                }
                if hunk.old.end >= ceiling || !can_sink(hunk, old, new) {
                    break;
                }
                *hunk = moved(hunk, |line| line + 1);
            }
            if let Some(best) = best {
                *hunk = best;
            }
        }
        floor = hunk.old.end + 1;
    }
}

fn moved(hunk: &Hunk, to: impl Fn(usize) -> usize) -> Hunk {
    Hunk {
        old: to(hunk.old.start)..to(hunk.old.end),
        new: to(hunk.new.start)..to(hunk.new.end),
    }
}

/// Whether what stands above the piece is its last element too.
fn can_rise(hunk: &Hunk, old: &[usize], new: &[usize]) -> bool {
    let (sequence, piece) = side(hunk, old, new);
    piece.start > 0 && sequence.get(piece.start - 1) == sequence.get(piece.end - 1)
}

/// Whether what stands below the piece is its first element too.
fn can_sink(hunk: &Hunk, old: &[usize], new: &[usize]) -> bool {
    let (sequence, piece) = side(hunk, old, new);
    sequence
        .get(piece.end)
        .is_some_and(|below| sequence.get(piece.start) == Some(below))
}

/// The sequence in which the piece is not empty.
fn side<'s>(hunk: &Hunk, old: &'s [usize], new: &'s [usize]) -> (&'s [usize], Range<usize>) {
    if hunk.old.is_empty() {
        (new, hunk.new.clone())
    } else {
        (old, hunk.old.clone())
    }
}
