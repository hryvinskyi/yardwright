//! How a work item is referred to: by its reference in an outside tracker, or by its local id.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::ItemId;
use crate::ref_scheme::shipped_canonical;
use crate::text::{has_control, hides_or_breaks};

/// A reference to a work item in an outside tracker, `scheme:value` (`gh:acme/web#12`).
///
/// The scheme is 1 to 16 characters: a lowercase letter, then lowercase letters, digits, `+`, `.`
/// or `-`. The value is 1 to 200 characters with no control characters and no whitespace at either
/// end. A value of a scheme this crate ships is kept in that scheme's canonical form (a `gh` value
/// in lower case), so two spellings of one reference are one reference.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ExternalRef {
    scheme: String,
    value: String,
}

/// Why a text is not an external reference.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExternalRefError {
    /// The text has no `:` between scheme and value.
    #[error("an external reference is written 'scheme:value'")]
    MissingScheme,
    /// The scheme breaks its character rules.
    #[error(
        "a reference scheme is 1 to 16 characters: a lowercase letter, then lowercase letters, digits, '+', '.' or '-'"
    )]
    InvalidScheme,
    /// The value is empty, too long, has control characters or whitespace at an end.
    #[error(
        "a reference value is 1 to 200 characters, with no control characters and no spaces at either end"
    )]
    InvalidValue,
    /// The value has a character that nobody sees, where people decide by the reference.
    #[error("it holds a character that nobody sees")]
    Hidden,
    /// The value does not have the shape its scheme gives its values.
    #[error("a '{scheme}' reference is written {scheme}:{shape}")]
    Refused {
        /// The scheme.
        scheme: String,
        /// The shape its values have.
        shape: &'static str,
    },
}

impl ExternalRef {
    /// The most characters a scheme has; a scheme is ASCII, so it is also its length in bytes.
    pub const LONGEST_SCHEME: usize = 16;

    /// The most characters a value has.
    pub const LONGEST_VALUE: usize = 200;

    /// Parses `scheme:value`, splitting at the first `:`, and writes the value of a shipped scheme
    /// in its canonical form.
    ///
    /// # Errors
    /// [`ExternalRefError`] naming the part that is invalid.
    pub fn parse(text: &str) -> Result<Self, ExternalRefError> {
        let (scheme, value) = text
            .split_once(':')
            .ok_or(ExternalRefError::MissingScheme)?;
        let mut scheme_chars = scheme.chars();
        let scheme_ok = scheme_chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && scheme.len() <= Self::LONGEST_SCHEME
            && scheme_chars
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+.-".contains(c));
        if !scheme_ok {
            return Err(ExternalRefError::InvalidScheme);
        }
        let value_ok = !value.is_empty()
            && value.chars().count() <= Self::LONGEST_VALUE
            && !has_control(value)
            && value.trim() == value;
        if !value_ok {
            return Err(ExternalRefError::InvalidValue);
        }
        let value =
            shipped_canonical(scheme, value).map_err(|refused| ExternalRefError::Refused {
                scheme: scheme.to_owned(),
                shape: refused.shape,
            })?;
        Ok(Self {
            scheme: scheme.to_owned(),
            value,
        })
    }

    /// Parses the reference of an item by which other people decide something: they see every character of it.
    ///
    /// # Errors
    /// [`ExternalRefError`] when the text is no reference, or its value holds a hidden character.
    pub fn parse_seen(text: &str) -> Result<Self, ExternalRefError> {
        let reference = Self::parse(text)?;
        if reference.value.contains(hides_or_breaks) {
            return Err(ExternalRefError::Hidden);
        }
        Ok(reference)
    }

    /// A reference this crate built from parts that already hold its scheme's rules and its
    /// canonical form, so nothing is checked again.
    pub(crate) fn assembled(scheme: &str, value: String) -> Self {
        Self {
            scheme: scheme.to_owned(),
            value,
        }
    }

    /// The scheme (`gh`).
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// The value after the scheme (`acme/web#12`).
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for ExternalRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.scheme, self.value)
    }
}

impl TryFrom<String> for ExternalRef {
    type Error = ExternalRefError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ExternalRef> for String {
    fn from(value: ExternalRef) -> String {
        value.to_string()
    }
}

/// How a work item is named by the people and tools that refer to it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemKey {
    /// By its reference in an outside tracker.
    External(ExternalRef),
    /// By its local id.
    Local(ItemId),
}

impl ItemKey {
    /// Parses a key as people type it: digits are a local id, anything else an external reference.
    ///
    /// # Errors
    /// [`ExternalRefError`] when the text is neither.
    pub fn parse(text: &str) -> Result<Self, ExternalRefError> {
        if !text.is_empty()
            && text.chars().all(|c| c.is_ascii_digit())
            && let Ok(number) = text.parse::<u64>()
        {
            return Ok(Self::Local(ItemId(number)));
        }
        ExternalRef::parse(text).map(Self::External)
    }
}

impl fmt::Display for ItemKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::External(reference) => reference.fmt(f),
            Self::Local(id) => id.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_ref_table() {
        let long_value = format!("x:{}", "v".repeat(200));
        let too_long_value = format!("x:{}", "v".repeat(201));
        type Expected<'a> = Result<(&'a str, &'a str), ExternalRefError>;
        let cases: &[(&str, Expected<'_>)] = &[
            ("gh:acme/web#12", Ok(("gh", "acme/web#12"))),
            ("jira:ACME-1", Ok(("jira", "ACME-1"))),
            ("x+y.z-1:a b", Ok(("x+y.z-1", "a b"))),
            (
                "url:https://example.com/a",
                Ok(("url", "https://example.com/a")),
            ),
            (
                long_value.as_str(),
                Ok(("x", long_value.trim_start_matches("x:"))),
            ),
            ("acme-web-12", Err(ExternalRefError::MissingScheme)),
            (":value", Err(ExternalRefError::InvalidScheme)),
            ("1gh:x", Err(ExternalRefError::InvalidScheme)),
            ("GH:x", Err(ExternalRefError::InvalidScheme)),
            ("abcdefghijklmnopq:x", Err(ExternalRefError::InvalidScheme)),
            ("gh_x:y", Err(ExternalRefError::InvalidScheme)),
            ("gh:", Err(ExternalRefError::InvalidValue)),
            ("gh: x", Err(ExternalRefError::InvalidValue)),
            ("gh:x ", Err(ExternalRefError::InvalidValue)),
            ("gh:a\nb", Err(ExternalRefError::InvalidValue)),
            (too_long_value.as_str(), Err(ExternalRefError::InvalidValue)),
            (
                "gh:not-an-issue",
                Err(ExternalRefError::Refused {
                    scheme: "gh".to_owned(),
                    shape: "owner/repo#number",
                }),
            ),
        ];
        for (text, expected) in cases {
            let got = ExternalRef::parse(text);
            match expected {
                Ok((scheme, value)) => {
                    let got = got.unwrap();
                    assert_eq!((got.scheme(), got.value()), (*scheme, *value), "{text:?}");
                    assert_eq!(got.to_string(), *text);
                }
                Err(error) => assert_eq!(got.as_ref(), Err(error), "{text:?}"),
            }
        }
    }

    #[test]
    fn a_shipped_scheme_keeps_one_form_and_others_keep_theirs() {
        let typed = ExternalRef::parse("gh:Acme/Widgets#42").unwrap();
        assert_eq!(typed.value(), "acme/widgets#42");
        assert_eq!(typed, ExternalRef::parse("gh:acme/widgets#42").unwrap());
        let read: ExternalRef = serde_json::from_str("\"gh:ACME/Widgets#42\"").unwrap();
        assert_eq!(read, typed);
        assert_eq!(ExternalRef::parse("jira:ACME-1").unwrap().value(), "ACME-1");
        let refused = ExternalRef::parse("gh:acme").unwrap_err();
        assert_eq!(
            refused.to_string(),
            "a 'gh' reference is written gh:owner/repo#number"
        );
    }

    #[test]
    fn item_key_reads_digits_as_a_local_id() {
        assert_eq!(ItemKey::parse("42").unwrap(), ItemKey::Local(ItemId(42)));
        assert_eq!(
            ItemKey::parse("gh:acme/web#12").unwrap(),
            ItemKey::External(ExternalRef::parse("gh:acme/web#12").unwrap())
        );
        assert_eq!(ItemKey::parse("abc"), Err(ExternalRefError::MissingScheme));
        assert_eq!(ItemKey::parse(""), Err(ExternalRefError::MissingScheme));
        assert_eq!(ItemKey::Local(ItemId(7)).to_string(), "7");
    }
}
