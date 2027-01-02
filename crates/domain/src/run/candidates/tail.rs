//! The end of what a command printed.

use std::iter::Peekable;
use std::str::Chars;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The end of what a command printed: lines of 16384 bytes at most together, with no control characters but
/// line breaks and tabs. It may be empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OutputTail(String);

/// Why a text is no such end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "the end of what a command printed is 16384 bytes at most, with no control characters but line breaks and tabs"
)]
pub struct OutputTailError;

impl OutputTail {
    /// The most of it, in bytes.
    pub const MAX_BYTES: usize = 16 * 1024;

    /// Parses a text.
    ///
    /// # Errors
    /// [`OutputTailError`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, OutputTailError> {
        if text.len() > Self::MAX_BYTES || !text.chars().all(is_kept) {
            return Err(OutputTailError);
        }
        Ok(Self(text.to_owned()))
    }

    /// The end of what was `printed`, without what a terminal would act on, and whether something before it
    /// was cut. It starts where a line does, unless the last line alone is too long.
    pub fn of(printed: &str) -> (Self, bool) {
        let seen = without_sequences(printed);
        let from = seen.ceil_char_boundary(seen.len().saturating_sub(Self::MAX_BYTES));
        let (before, end) = seen.split_at(from);
        let starts_a_line = before.is_empty() || before.ends_with('\n');
        let next_line = end.split_once('\n').map(|(_, rest)| rest);
        let end = match next_line.filter(|rest| !rest.trim().is_empty()) {
            Some(rest) if !starts_a_line => rest,
            Some(_) | None => end,
        };
        (Self(end.to_owned()), !before.is_empty())
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for OutputTail {
    type Error = OutputTailError;

    fn try_from(text: String) -> Result<Self, OutputTailError> {
        Self::parse(&text)
    }
}

impl From<OutputTail> for String {
    fn from(tail: OutputTail) -> Self {
        tail.0
    }
}

fn is_kept(sign: char) -> bool {
    !sign.is_control() || matches!(sign, '\n' | '\t')
}

/// `text` without control characters but line breaks and tabs, and without the sequences by which a program
/// colours what it prints, moves over it, or names a window or a link.
fn without_sequences(text: &str) -> String {
    let mut seen = String::with_capacity(text.len());
    let mut signs = text.chars().peekable();
    while let Some(sign) = signs.next() {
        if sign == '\u{1b}' {
            skip_sequence(&mut signs);
        } else if is_kept(sign) {
            seen.push(sign);
        }
    }
    seen
}

/// Passes what follows an escape character and belongs to it.
fn skip_sequence(signs: &mut Peekable<Chars<'_>>) {
    if signs.next_if_eq(&'[').is_some() {
        while signs.next_if(|one| matches!(one, ' '..='?')).is_some() {}
        signs.next_if(|one| matches!(one, '@'..='~'));
    } else if signs.next_if_eq(&']').is_some() {
        // A text, such as an address, up to a bell or the next escape. One without an end goes no further
        // than its line.
        while signs
            .next_if(|one| !matches!(one, '\u{7}' | '\u{1b}' | '\n'))
            .is_some()
        {}
        if signs.next_if_eq(&'\u{1b}').is_some() {
            signs.next_if_eq(&'\\');
        }
    } else {
        while signs.next_if(|one| matches!(one, ' '..='/')).is_some() {}
        signs.next_if(|one| matches!(one, '0'..='~'));
    }
}
