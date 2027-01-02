//! That somebody checked a statement against the code.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::address::{AddressText, CheckedAddress};
use crate::commit::CommitSha;
use crate::ids::{CheckId, DocumentId, MemberId, VersionId};
use crate::repo::RepoId;
use crate::run::RunKey;
use crate::text::{is_sha256, string_value, written};

/// The digest of what a paragraph says, whatever its lines and spaces are. A statement is known by it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ParagraphDigest(String);

/// Why a text is no digest of a paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of a paragraph is 64 lowercase hexadecimal digits")]
pub struct ParagraphDigestError;

impl ParagraphDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`ParagraphDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ParagraphDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ParagraphDigestError)
        }
    }
}

string_value!(ParagraphDigest, ParagraphDigestError);

/// What somebody wrote to a check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CheckWords(String);

/// Why a text cannot be written to a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("what is said to a check is 1 to {} characters", CheckWords::MOST)]
pub struct CheckWordsError;

impl CheckWords {
    const MOST: usize = 2000;

    /// Parses the words, without the blank space at both ends.
    ///
    /// # Errors
    /// [`CheckWordsError`] when they are empty, too long or have a control character.
    pub fn parse(text: &str) -> Result<Self, CheckWordsError> {
        let words = written(text, Self::MOST).ok_or(CheckWordsError)?;
        Ok(Self(words.to_owned()))
    }
}

string_value!(CheckWords, CheckWordsError);

/// A statement that somebody held against the code and found true.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementCheck {
    pub id: CheckId,
    pub document: DocumentId,
    pub paragraph: ParagraphDigest,
    /// The latest version of the document at that time.
    pub version: VersionId,
    pub by: MemberId,
    /// The run whose agent checked it.
    pub run: Option<RunKey>,
    pub at: OffsetDateTime,
    pub said: Option<CheckWords>,
    /// What the statement rests on. Never empty.
    pub addresses: Vec<CheckedAddress>,
    /// The addresses in the paragraph that whoever checked it took out, as it does not rest on them.
    pub left_out: Vec<AddressText>,
}

/// Since when a check counts: its default branches had the code that it is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InForce {
    /// The commits in which this was seen.
    pub commits: BTreeMap<RepoId, CommitSha>,
    pub at: OffsetDateTime,
}

/// A check as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptCheck {
    pub check: StatementCheck,
    /// None while the code that it is of is in no default branch.
    pub in_force: Option<InForce>,
}
