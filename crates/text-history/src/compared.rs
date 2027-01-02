//! What a person is shown of the difference between two texts: the lines that changed, and some around them.

use std::collections::HashMap;
use std::ops::Range;

use similar::{Algorithm, DiffOp, capture_diff_slices, group_diff_ops};

use crate::difference::Lines;

/// What became of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    /// Both texts have it.
    Kept,
    /// Only the earlier text has it.
    Removed,
    /// Only the later text has it.
    Added,
}

/// A place where two texts differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place<'t> {
    /// The number of its first line in the earlier text, from 1.
    pub earlier: usize,
    /// The number of its first line in the later text, from 1.
    pub later: usize,
    /// Its lines without their ends, in the order they are read.
    pub lines: Vec<(Fate, &'t str)>,
}

/// The places where `later` differs from `earlier`, each with up to `around` lines before and after it that
/// did not change; none where the texts are the same.
pub fn compared<'t>(earlier: &'t str, later: &'t str, around: usize) -> Vec<Place<'t>> {
    let (old, new) = (Lines::of(earlier), Lines::of(later));
    let mut numbers = HashMap::new();
    let (old_numbers, new_numbers) = (old.numbered(&mut numbers), new.numbered(&mut numbers));
    let ops = capture_diff_slices(Algorithm::Myers, &old_numbers, &new_numbers);
    let place = |ops: &Vec<DiffOp>| {
        let first = ops.first()?;
        let mut lines = Vec::new();
        let mut tell = |fate: Fate, text: &Lines<'t>, range: Range<usize>| {
            let told = text.at(range).iter();
            lines.extend(told.map(|line| (fate, line.trim_end_matches(['\r', '\n']))));
        };
        for op in ops {
            if matches!(op, DiffOp::Equal { .. }) {
                tell(Fate::Kept, &new, op.new_range());
            } else {
                tell(Fate::Removed, &old, op.old_range());
                tell(Fate::Added, &new, op.new_range());
            }
        }
        Some(Place {
            earlier: first.old_range().start + 1,
            later: first.new_range().start + 1,
            lines,
        })
    };
    let places = group_diff_ops(ops, around);
    let differ = |ops: &&Vec<DiffOp>| ops.iter().any(|op| !matches!(op, DiffOp::Equal { .. }));
    places.iter().filter(differ).filter_map(place).collect()
}
