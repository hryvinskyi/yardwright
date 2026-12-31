//! Lists and lines whose length is known beforehand, so that all that is said of a candidate fits in one
//! answer.

use std::collections::BTreeSet;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::text::{has_control, one_line, string_value};

/// Things that a person picked: 1 to 500, each once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Picked<T>(Vec<T>);

/// Why a list is not what somebody picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("1 to 500 are picked, each once")]
pub struct PickedError;

impl<T: Ord> Picked<T> {
    /// The most that are picked.
    pub const MAX: usize = 500;

    /// The list of `them`.
    ///
    /// # Errors
    /// [`PickedError`] for an empty list, one too long, and one that has something twice.
    pub fn new(them: Vec<T>) -> Result<Self, PickedError> {
        let apart: BTreeSet<&T> = them.iter().collect();
        if them.is_empty() || them.len() > Self::MAX || apart.len() != them.len() {
            return Err(PickedError);
        }
        Ok(Self(them))
    }
}

impl<T> Picked<T> {
    /// All of them, in the order they were given.
    pub fn all(&self) -> &[T] {
        &self.0
    }
}

impl<'de, T: Deserialize<'de> + Ord> Deserialize<'de> for Picked<T> {
    fn deserialize<D: Deserializer<'de>>(given: D) -> Result<Self, D::Error> {
        Self::new(Vec::deserialize(given)?).map_err(D::Error::custom)
    }
}

/// The beginning of a list, `MOST` of it at most, and how much longer the list is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirstOf<T, const MOST: usize> {
    first: Vec<T>,
    more: u32,
}

impl<T, const MOST: usize> FirstOf<T, MOST> {
    /// The beginning of `all`.
    pub fn of(all: impl IntoIterator<Item = T>) -> Self {
        let mut all = all.into_iter();
        let first = all.by_ref().take(MOST).collect();
        Self {
            first,
            more: u32::try_from(all.count()).unwrap_or(u32::MAX),
        }
    }

    /// Those that are told.
    pub fn first(&self) -> &[T] {
        &self.first
    }

    /// How many come after them.
    pub const fn more(&self) -> u32 {
        self.more
    }
}

impl<'de, T: Deserialize<'de>, const MOST: usize> Deserialize<'de> for FirstOf<T, MOST> {
    fn deserialize<D: Deserializer<'de>>(given: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Told<T> {
            first: Vec<T>,
            more: u32,
        }

        let Told { first, more } = Told::deserialize(given)?;
        if first.len() > MOST {
            return Err(D::Error::custom(format_args!(
                "it is the first {MOST} at most"
            )));
        }
        Ok(Self { first, more })
    }
}

/// A line that somebody outside yw wrote, where many of them are told at once: 256 bytes without control
/// characters. Characters that a reader would not see stay in it, for whoever shows it to make them seen.
/// It may be empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ShortLine(String);

/// Why a text is no such line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("it is one line of 256 bytes at most")]
pub struct ShortLineError;

impl ShortLine {
    /// The longest line, in bytes.
    pub const MAX_BYTES: usize = 256;

    /// Parses a line.
    ///
    /// # Errors
    /// [`ShortLineError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ShortLineError> {
        if has_control(text) || text.len() > Self::MAX_BYTES {
            Err(ShortLineError)
        } else {
            Ok(Self(text.to_owned()))
        }
    }

    /// The words of `text` on one line, cut to the longest a line may be.
    pub fn of(text: &str) -> Self {
        let mut line = one_line(text, Self::MAX_BYTES).unwrap_or_default();
        line.truncate(line.floor_char_boundary(Self::MAX_BYTES));
        Self(line)
    }
}

string_value!(ShortLine, ShortLineError);
