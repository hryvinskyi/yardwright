//! The name a client gives to one sending, by which the same sending repeated is known.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::error::ItemError;
use crate::run::RunKey;
use crate::text::{is_slug, string_value};

/// The name a client gives to one sending of something new, by which the same sending repeated after
/// a lost answer finds what it made: 1 to 64 lowercase letters, digits or dashes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SendingKey(String);

impl SendingKey {
    /// Parses a key.
    ///
    /// # Errors
    /// [`ItemError::SendingKey`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        if is_slug(text, 64, &['-']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ItemError::SendingKey)
        }
    }

    /// The key of what is made for the answer of `run`. A run's key is of the same characters, and
    /// short enough to follow the word.
    pub(crate) fn of_the_answer_of(run: &RunKey) -> Self {
        Self(format!("answered-{run}"))
    }

    /// The key these 32 bytes spell, such as a digest of what is sent: the same thing sent again
    /// goes under the same key.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        let mut key = String::with_capacity(64);
        for byte in bytes {
            let _ = write!(key, "{byte:02x}");
        }
        Self(key)
    }
}

string_value!(SendingKey, ItemError);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_of_a_sending_is_1_to_64_lowercase_letters_digits_or_dashes() {
        assert!(SendingKey::parse(&"a1-".repeat(21)).is_ok());
        let spelled = SendingKey::from_bytes([0xa1; 32]);
        assert_eq!(SendingKey::parse(&"a1".repeat(32)), Ok(spelled));
        for key in ["", "A1", "a b", &"a".repeat(65)] {
            assert_eq!(
                SendingKey::parse(key),
                Err(ItemError::SendingKey),
                "{key:?}"
            );
        }
    }
}
