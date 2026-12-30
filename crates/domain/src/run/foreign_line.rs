//! A line that somebody outside yw wrote, on its way to a person.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::{has_control, one_line, string_value};

/// The title of a pull request or a commit, or a branch as its forge names it: one line without control
/// characters. Characters that a reader would not see stay in it, for whoever shows it to make them
/// seen. It may be empty. It is to be shown, and at most read for the issues it names: no branch and no
/// command is made of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ForeignLine(String);

/// Why a text is no such line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("it is one line of 300 characters at most")]
pub struct ForeignLineError;

impl ForeignLine {
    /// The longest line, in characters.
    pub const MAX_CHARS: usize = 300;

    /// Parses a line.
    ///
    /// # Errors
    /// [`ForeignLineError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ForeignLineError> {
        if has_control(text) || text.chars().count() > Self::MAX_CHARS {
            Err(ForeignLineError)
        } else {
            Ok(Self(text.to_owned()))
        }
    }

    /// The words of `text` on one line, cut to the longest a line may be.
    pub fn of(text: &str) -> Self {
        Self(one_line(text, Self::MAX_CHARS).unwrap_or_default())
    }
}

string_value!(ForeignLine, ForeignLineError);
