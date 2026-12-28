//! A commit, by its hexadecimal name, wherever yw names one: the commit a hold waits on, the merge
//! base a footprint is measured from, a deployment's commit, a pull request's head.

use serde::{Deserialize, Serialize};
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
}

impl CommitSha {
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

    /// Whether both can be names of one commit: one of them begins with the other, as a name does
    /// with its abbreviation.
    pub fn names_same(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0) || other.0.starts_with(&self.0)
    }
}

string_value!(CommitSha, CommitShaError);
