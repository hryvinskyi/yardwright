//! What the forms of a machine's settings have in common: the first rules of a text that is typed, and
//! the rows of a list that are made of those a person was shown.

use std::collections::BTreeSet;

/// Why a text cannot stand, whatever it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextFault {
    /// It says nothing.
    Empty,
    /// It is longer than it may be.
    Long,
    /// It has a character that cannot stand there.
    Character,
}

/// Whether `text` says something, is no longer than it may be, and has only characters that can stand
/// in it.
pub(super) fn keeps_to(
    text: &str,
    is_long: bool,
    stands: impl Fn(char) -> bool,
) -> Result<(), TextFault> {
    if text.trim().is_empty() {
        Err(TextFault::Empty)
    } else if is_long {
        Err(TextFault::Long)
    } else if text.chars().all(stands) {
        Ok(())
    } else {
        Err(TextFault::Character)
    }
}

/// The longest name of an environment variable, in bytes.
pub(super) const MAX_VARIABLE_BYTES: usize = 100;

/// Whether `name` can name an environment variable.
pub(super) fn names_a_variable(name: &str) -> Result<(), TextFault> {
    let is_long = name.len() > MAX_VARIABLE_BYTES;
    keeps_to(name, is_long, |c| c.is_ascii_alphanumeric() || c == '_')?;
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(TextFault::Character);
    }
    Ok(())
}

/// A row that is wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedRow<T> {
    /// The row it is made of, by its place in the list that was shown; `None` for a new one.
    pub was: Option<usize>,
    /// What it is to be.
    pub is: T,
}

/// The rows that say what `is` holds, each made of the one at its place in `was`: no two of the same
/// one.
///
/// # Errors
/// The place of the first row that is made of one that a row before it is made of.
pub(super) fn made_of<T>(
    was: impl Iterator<Item = Option<usize>>,
    is: impl IntoIterator<Item = T>,
) -> Result<Vec<WantedRow<T>>, usize> {
    let mut taken = BTreeSet::new();
    let rows = was.zip(is).enumerate();
    rows.map(|(at, (was, is))| {
        if was.is_some_and(|was| !taken.insert(was)) {
            return Err(at);
        }
        Ok(WantedRow { was, is })
    })
    .collect()
}
