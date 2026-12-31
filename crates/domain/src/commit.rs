//! A commit, by its hexadecimal name, wherever yw names one: the commit a hold waits on, the merge
//! base a footprint is measured from, a deployment's commit, a pull request's head.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::text::string_value;

/// A commit, by its hexadecimal name: 4 to 64 hexadecimal digits, kept in lowercase, so an
/// abbreviated name and the full one of a SHA-1 or a SHA-256 repository are both accepted, and
/// two spellings of one name are one value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommitSha(String);

/// Why a text is not a commit name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CommitShaError {
    /// The text is not 4 to 64 hexadecimal digits.
    #[error("a commit is named by 4 to 64 hexadecimal digits")]
    Malformed,
    /// The text is not the whole name of a commit where that is asked for.
    #[error("the commit is to be named in full: give all of its 40 or 64 hexadecimal digits")]
    NotFull,
}

impl CommitSha {
    const SHORT: usize = 12;

    /// Parses a commit name, trimming whitespace at both ends and lowercasing it.
    ///
    /// # Errors
    /// [`CommitShaError::Malformed`] when the text is not 4 to 64 hexadecimal digits.
    pub fn parse(value: &str) -> Result<Self, CommitShaError> {
        let value = value.trim();
        if (4..=64).contains(&value.len()) && value.chars().all(|c| c.is_ascii_hexdigit()) {
            Ok(Self(value.to_ascii_lowercase()))
        } else {
            Err(CommitShaError::Malformed)
        }
    }

    /// Parses the full name of a commit, as [`Self::parse`] does: what a person agreed to is one commit,
    /// and a short name can come to stand for another one.
    ///
    /// # Errors
    /// [`CommitShaError::NotFull`] when the text is not 40 or 64 hexadecimal digits.
    pub fn parse_full(value: &str) -> Result<Self, CommitShaError> {
        match Self::parse(value) {
            Ok(commit) if matches!(commit.0.len(), 40 | 64) => Ok(commit),
            Ok(_) | Err(_) => Err(CommitShaError::NotFull),
        }
    }

    /// The beginning of the name, as much as a person needs to tell the commit from others.
    pub fn short(&self) -> &str {
        self.0.get(..Self::SHORT).unwrap_or(&self.0)
    }

    /// Whether both can be names of one commit: one of them begins with the other, as a name does
    /// with its abbreviation.
    pub fn names_same(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0) || other.0.starts_with(&self.0)
    }
}

string_value!(CommitSha, CommitShaError);

/// Reads a field that names a commit [in full](CommitSha::parse_full).
///
/// # Errors
/// That of the reader for a text that does not, and for what is no text.
pub fn read_full<'de, D: Deserializer<'de>>(deserializer: D) -> Result<CommitSha, D::Error> {
    let text = String::deserialize(deserializer)?;
    CommitSha::parse_full(&text).map_err(D::Error::custom)
}

/// Reads a field that names a commit [in full](CommitSha::parse_full) or is null.
///
/// # Errors
/// Those of [`read_full`].
pub fn read_full_if_any<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<CommitSha>, D::Error> {
    let text = Option::<String>::deserialize(deserializer)?;
    let commit = text.map(|text| CommitSha::parse_full(&text)).transpose();
    commit.map_err(D::Error::custom)
}
