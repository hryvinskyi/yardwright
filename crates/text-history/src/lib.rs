//! Two versions of a text: an earlier one kept as what makes it of a later one, and what a person is shown of
//! the difference between them ([`compared`]).
//!
//! Whoever keeps every version of a text keeps the last one whole, and each earlier one as the difference from
//! the one that came after it: [`Packed::earlier`]. To read an earlier one, they unpack from the nearest whole
//! text on. A whole one now and then ([`Packed::whole`]) keeps that way short.
//!
//! A difference put onto another text than it was made of can give a text that nobody wrote: whoever keeps
//! them keeps a digest of each text beside it, too.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod compared;
mod difference;

use std::io::{BufReader, Read};

use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder};

pub use compared::{Fate, Place, compared};

/// A text, whole or as its difference from a later one, in the bytes it is kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packed(Vec<u8>);

/// Why no text comes of what is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    /// It is a difference, and no later text was given.
    #[error("a difference needs the text that came after")]
    NoLaterText,
    /// The bytes are none that a text was packed into, or the difference is of another text.
    #[error("what is kept is damaged, or is the difference from another text")]
    Damaged,
    /// The text is longer than whoever reads it takes.
    #[error("the text is longer than allowed")]
    TooLong,
}

/// What the first byte says of the rest.
const WHOLE: u8 = 0;
const DIFFERENCE: u8 = 1;

impl Packed {
    /// `text` by itself.
    pub fn whole(text: &str) -> Self {
        Self::of(WHOLE, text.as_bytes())
    }

    /// `text` as what makes it of `later`, or whole where that is shorter.
    pub fn earlier(text: &str, later: &str) -> Self {
        let difference = Self::of(DIFFERENCE, &difference::between(later, text));
        // A text that has little in common with the later one.
        if difference.0.len() * 4 > text.len() {
            let whole = Self::whole(text);
            if whole.0.len() <= difference.0.len() {
                return whole;
            }
        }
        difference
    }

    fn of(form: u8, body: &[u8]) -> Self {
        let mut packed = vec![form];
        // Reading from memory into memory does not fail.
        let _ = DeflateEncoder::new(body, Compression::default()).read_to_end(&mut packed);
        Self(packed)
    }

    /// What [`Packed::into_bytes`] gave.
    pub const fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// The bytes to keep.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    /// Whether it is unpacked without a later text.
    pub fn is_whole(&self) -> bool {
        self.0.first() == Some(&WHOLE)
    }

    /// The text, at most `most` bytes of it; `later` is the one that came after it, where it is known.
    ///
    /// # Errors
    /// [`Unreadable`] when no text comes of the bytes.
    pub fn unpacked(&self, later: Option<&str>, most: usize) -> Result<String, Unreadable> {
        let (form, body) = self.0.split_first().ok_or(Unreadable::Damaged)?;
        let text = match (*form, later) {
            (WHOLE, _) => inflated(body, most)?,
            (DIFFERENCE, None) => return Err(Unreadable::NoLaterText),
            (DIFFERENCE, Some(later)) => {
                let steps = BufReader::new(DeflateDecoder::new(body));
                difference::put(later.as_bytes(), steps, most)?
            }
            (_, _) => return Err(Unreadable::Damaged),
        };
        String::from_utf8(text).map_err(|_| Unreadable::Damaged)
    }
}

/// What was compressed into `body`, if it is no longer than `most`.
fn inflated(body: &[u8], most: usize) -> Result<Vec<u8>, Unreadable> {
    let mut whole = Vec::new();
    let limit = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
    DeflateDecoder::new(body)
        .take(limit)
        .read_to_end(&mut whole)
        .map_err(|_| Unreadable::Damaged)?;
    if whole.len() > most {
        return Err(Unreadable::TooLong);
    }
    Ok(whole)
}

#[cfg(test)]
mod tests;
