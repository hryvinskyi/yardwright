//! An address of the code in a statement, and the proof of what was there.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::commit::CommitSha;
use crate::document::ContentDigest;
use crate::ids::DocumentId;
use crate::repo::RepoId;
use crate::text::{has_control, string_value};

/// An address as somebody wrote it: `src/fees.rs:10-14`, `Fees::total`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AddressText(String);

/// Why a text is no address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "an address of code is 1 to {} characters on one line",
    AddressText::MOST
)]
pub struct AddressTextError;

impl AddressText {
    const MOST: usize = 1000;

    /// Parses an address, without the blank space at both ends.
    ///
    /// # Errors
    /// [`AddressTextError`] when the text is empty, too long or has a control character.
    pub fn parse(text: &str) -> Result<Self, AddressTextError> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > Self::MOST || has_control(text) {
            return Err(AddressTextError);
        }
        Ok(Self(text.to_owned()))
    }
}

string_value!(AddressText, AddressTextError);

/// How much of the code has to stay the same for a statement to hold, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckLevel {
    /// It is there.
    Exists,
    /// Every character of some lines, or of a file.
    Text,
    /// What those who use it depend on.
    Signature,
    /// The signature and the body.
    Definition,
    /// What a function does by calling another one.
    Behaviour,
}

impl CheckLevel {
    /// The name by which it is kept and asked for.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Exists => "exists",
            Self::Text => "text",
            Self::Signature => "signature",
            Self::Definition => "definition",
            Self::Behaviour => "behaviour",
        }
    }
}

/// The rules by which a digest was made. Digests by other rules say nothing about each other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProofRules(String);

/// Why a text names no rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "the rules of a proof are named by 1 to {} characters on one line",
    ProofRules::MOST
)]
pub struct ProofRulesError;

impl ProofRules {
    const MOST: usize = 2000;

    /// Parses the name of some rules.
    ///
    /// # Errors
    /// [`ProofRulesError`] when the text is empty, too long or has a control character.
    pub fn parse(text: &str) -> Result<Self, ProofRulesError> {
        if text.is_empty() || text.chars().count() > Self::MOST || has_control(text) {
            return Err(ProofRulesError);
        }
        Ok(Self(text.to_owned()))
    }
}

string_value!(ProofRules, ProofRulesError);

/// What was at an address, on one level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeProof {
    pub level: CheckLevel,
    pub digest: ContentDigest,
    /// The digest of every whole file that the proof is of: while it is the same, so is the code, whatever the
    /// rules. None where no files say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<ContentDigest>,
    pub rules: ProofRules,
}

/// Who made a proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofSource {
    /// The server, from the code graph that was published to it.
    Server,
    /// The machine of whoever checked the statement, from their clone.
    Machine,
}

/// An address of a statement that was checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckedAddress {
    pub written: AddressText,
    /// What the code at the address is said to call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reaches: Option<AddressText>,
    pub repo: RepoId,
    /// Where it was, from the root of the repository.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    pub commit: CommitSha,
    pub proof: CodeProof,
    pub source: ProofSource,
}

impl CheckedAddress {
    /// Whether both are of one address, whatever was there and however closely it was looked at.
    pub fn is_of_the_same(&self, other: &Self) -> bool {
        self.written == other.written && self.reaches == other.reaches && self.repo == other.repo
    }
}

/// That an address in a document led somewhere once, so that it is known to be one when it leads nowhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownAddress {
    pub document: DocumentId,
    pub written: AddressText,
    pub repo: RepoId,
    pub path: String,
    pub symbol: Option<String>,
    /// The commit in which it was seen first.
    pub commit: CommitSha,
}
