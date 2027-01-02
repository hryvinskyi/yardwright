//! The difference between two texts by their lines, in bytes.
//!
//! It is a row of steps along the later text: how many bytes of it to take, how many to leave out, and what to
//! put in there. What is behind the last step is taken.

use std::collections::HashMap;
use std::io::{self, BufRead, Read};
use std::ops::Range;

use similar::{Algorithm, DiffOp, capture_diff_slices};

use crate::Unreadable;

/// What makes `earlier` of `later`.
pub(crate) fn between(later: &str, earlier: &str) -> Vec<u8> {
    let (old, new) = (Lines::of(later), Lines::of(earlier));
    let mut numbers = HashMap::new();
    let (old_numbers, new_numbers) = (old.numbered(&mut numbers), new.numbered(&mut numbers));
    let mut steps = Vec::new();
    let mut taken = 0;
    for op in capture_diff_slices(Algorithm::Myers, &old_numbers, &new_numbers) {
        let left_out = old.words(op.old_range()).len();
        if matches!(op, DiffOp::Equal { .. }) {
            taken += left_out;
            continue;
        }
        let put_in = new.words(op.new_range());
        for number in [taken, left_out, put_in.len()] {
            write_number(&mut steps, number);
        }
        steps.extend_from_slice(put_in.as_bytes());
        taken = 0;
    }
    steps
}

/// The lines of a text, each with its end.
pub(crate) struct Lines<'t>(Vec<&'t str>);

impl<'t> Lines<'t> {
    pub(crate) fn of(text: &'t str) -> Self {
        Self(text.split_inclusive('\n').collect())
    }

    /// The same number for the same line.
    pub(crate) fn numbered(&self, numbers: &mut HashMap<&'t str, usize>) -> Vec<usize> {
        let number = |line: &&'t str| {
            let next = numbers.len();
            *numbers.entry(line).or_insert(next)
        };
        self.0.iter().map(number).collect()
    }

    pub(crate) fn at(&self, lines: Range<usize>) -> &[&'t str] {
        self.0.get(lines).unwrap_or_default()
    }

    fn words(&self, lines: Range<usize>) -> String {
        self.at(lines).concat()
    }
}

/// The text that `steps` make of `later`, if it is no longer than `most`.
pub(crate) fn put(
    later: &[u8],
    mut steps: impl BufRead,
    most: usize,
) -> Result<Vec<u8>, Unreadable> {
    let mut text = Vec::new();
    let mut later = later;
    while !steps.fill_buf().map_err(damaged)?.is_empty() {
        let taken = read_number(&mut steps)?;
        let left_out = read_number(&mut steps)?;
        let put_in = read_number(&mut steps)?;
        add(&mut text, cut(&mut later, taken)?, most)?;
        cut(&mut later, left_out)?;
        if put_in > most - text.len() {
            return Err(Unreadable::TooLong);
        }
        let length = u64::try_from(put_in).unwrap_or(u64::MAX);
        let read = (&mut steps).take(length).read_to_end(&mut text);
        if read.map_err(damaged)? != put_in {
            return Err(Unreadable::Damaged);
        }
    }
    add(&mut text, later, most)?;
    Ok(text)
}

fn add(text: &mut Vec<u8>, piece: &[u8], most: usize) -> Result<(), Unreadable> {
    if piece.len() > most - text.len() {
        return Err(Unreadable::TooLong);
    }
    text.extend_from_slice(piece);
    Ok(())
}

/// The first `length` bytes, which `bytes` then has no more.
fn cut<'b>(bytes: &mut &'b [u8], length: usize) -> Result<&'b [u8], Unreadable> {
    let (piece, rest) = bytes.split_at_checked(length).ok_or(Unreadable::Damaged)?;
    *bytes = rest;
    Ok(piece)
}

fn damaged(_: io::Error) -> Unreadable {
    Unreadable::Damaged
}

/// Seven bits in a byte, the lowest first; the eighth says that more follow.
fn write_number(bytes: &mut Vec<u8>, mut number: usize) {
    loop {
        let low = u8::try_from(number & 0x7f).unwrap_or_default();
        number >>= 7;
        if number == 0 {
            bytes.push(low);
            return;
        }
        bytes.push(low | 0x80);
    }
}

fn read_number(bytes: &mut impl BufRead) -> Result<usize, Unreadable> {
    let mut number: usize = 0;
    let mut place = 0;
    loop {
        let mut byte = [0];
        bytes.read_exact(&mut byte).map_err(damaged)?;
        let [byte] = byte;
        let low = usize::from(byte & 0x7f);
        let shifted = low.checked_shl(place).ok_or(Unreadable::Damaged)?;
        if shifted >> place != low {
            return Err(Unreadable::Damaged);
        }
        number |= shifted;
        if byte & 0x80 == 0 {
            return Ok(number);
        }
        place += 7;
    }
}
