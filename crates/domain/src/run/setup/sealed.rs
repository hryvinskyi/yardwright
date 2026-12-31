//! What a person's browser and their machine say to each other so that the server between them reads
//! none of it.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A text that only the browser and the machine it passes between can open: base64 for addresses,
/// without padding.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct SealedText(String);

/// Why a text is no sealed one. It never holds any of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SealedTextError {
    /// There is nothing in it.
    #[error("a sealed text is not empty")]
    Empty,
    /// It is longer than any that is passed on.
    #[error("a sealed text has {} characters at most", SealedText::MAX_CHARS)]
    TooLong,
    /// A character is in it that no sealed text has.
    #[error("a sealed text has only the letters A to Z and a to z, digits, '-' and '_'")]
    Alphabet,
}

impl SealedText {
    /// The longest text, in characters.
    pub const MAX_CHARS: usize = 512 * 1024;

    /// Takes a text that is sealed.
    ///
    /// # Errors
    /// [`SealedTextError`] when it breaks the rule that the error names.
    pub fn parse(text: &str) -> Result<Self, SealedTextError> {
        Self::try_from(text.to_owned())
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SealedText {
    type Error = SealedTextError;

    fn try_from(text: String) -> Result<Self, SealedTextError> {
        let is_sealed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        if text.is_empty() {
            Err(SealedTextError::Empty)
        } else if !text.bytes().all(is_sealed) {
            Err(SealedTextError::Alphabet)
        } else if text.len() > Self::MAX_CHARS {
            Err(SealedTextError::TooLong)
        } else {
            Ok(Self(text))
        }
    }
}

/// Its length alone: the text is large, and says nothing to whoever reads a log.
impl fmt::Debug for SealedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SealedText({} characters)", self.0.len())
    }
}
