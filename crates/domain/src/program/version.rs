//! The version of the program on a machine, as that machine names it.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::string_value;

/// A version of the program, for a person to read: 1 to 64 ASCII letters, digits, `.`, `-` and `+`, of
/// which the first is a digit. Which of two versions is the newer one is not told here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProgramVersion(String);

/// The text is not written as a version is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a version is 1 to 64 letters, digits, '.', '-' and '+', and begins with a digit")]
pub struct ProgramVersionError;

impl ProgramVersion {
    /// The most characters of one.
    const MAX: usize = 64;

    /// Parses a version.
    ///
    /// # Errors
    /// [`ProgramVersionError`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ProgramVersionError> {
        let is_known = |byte: u8| byte.is_ascii_alphanumeric() || b".-+".contains(&byte);
        let begins = text
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_digit());
        if begins && text.len() <= Self::MAX && text.bytes().all(is_known) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ProgramVersionError)
        }
    }
}

string_value!(ProgramVersion, ProgramVersionError);

#[cfg(test)]
mod tests {
    use super::ProgramVersion;

    #[test]
    fn a_version_begins_with_a_digit_and_is_one_short_word() {
        let longest = format!("1.{}", "0".repeat(62));
        for (text, is_one) in [
            ("0.9.1", true),
            ("1.2.0-rc.1+build.5", true),
            (longest.as_str(), true),
            (&format!("{longest}0"), false),
            ("", false),
            ("v1.2.0", false),
            ("1.2 0", false),
            ("1.2.0\n", false),
        ] {
            assert_eq!(ProgramVersion::parse(text).is_ok(), is_one, "{text:?}");
        }
    }
}
