//! The texts of a proposal: digests, names and what somebody says.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::{has_control, is_sha256, one_line, string_value, written};

/// How much of a digest a person is shown and types.
const SHORT: usize = 12;

/// What tells a candidate from every other: the SHA-256 of all that decides its result, in 64 lowercase
/// hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CandidateDigest(String);

/// What tells a way to publish from every other: the SHA-256 of the program, of what it is set to and of the
/// names of its variables, in 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WayDigest(String);

/// The text is no digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest is 64 digits of 0-9 and a-f")]
pub struct NotADigest;

impl CandidateDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`NotADigest`].
    pub fn parse(text: &str) -> Result<Self, NotADigest> {
        is_sha256(text)
            .then(|| Self(text.to_owned()))
            .ok_or(NotADigest)
    }

    /// The beginning of it that a person is shown.
    pub fn short(&self) -> &str {
        self.0.get(..SHORT).unwrap_or(&self.0)
    }
}

impl WayDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`NotADigest`].
    pub fn parse(text: &str) -> Result<Self, NotADigest> {
        is_sha256(text)
            .then(|| Self(text.to_owned()))
            .ok_or(NotADigest)
    }
}

/// The beginning of a candidate's digest, by which a person names it: 1 to 64 hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CandidateStart(String);

/// The text begins no digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a candidate is named by the beginning of its id: 1 to 64 digits of 0-9 and a-f")]
pub struct NotAStart;

impl CandidateStart {
    /// Parses the beginning of a digest.
    ///
    /// # Errors
    /// [`NotAStart`].
    pub fn parse(text: &str) -> Result<Self, NotAStart> {
        let is_digit = |digit: char| matches!(digit, '0'..='9' | 'a'..='f');
        ((1..=64).contains(&text.len()) && text.chars().all(is_digit))
            .then(|| Self(text.to_owned()))
            .ok_or(NotAStart)
    }
}

string_value!(CandidateDigest, NotADigest);
string_value!(CandidateStart, NotAStart);
string_value!(WayDigest, NotADigest);

/// What a project calls a part of a candidate, such as a change, a check or the base: one line of 1 to 300
/// characters, without blank space at the ends.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProposedName(String);

/// The text is no such name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a name in a proposal is one line of 1 to 300 characters, without blank space at the ends")]
pub struct NotAProposedName;

impl ProposedName {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 300;

    /// Parses a name.
    ///
    /// # Errors
    /// [`NotAProposedName`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, NotAProposedName> {
        let is_name = !text.is_empty()
            && text.trim() == text
            && text.chars().count() <= Self::MAX_CHARS
            && !has_control(text);
        is_name
            .then(|| Self(text.to_owned()))
            .ok_or(NotAProposedName)
    }
}

string_value!(ProposedName, NotAProposedName);

/// What a version or an accepted request is called where something is published: one line of 1 to 500
/// characters, without blank space at the ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WhatItIsCalled(String);

/// The text is no such name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "what a version or a request is called is one line of 1 to 500 characters, without blank space at the ends"
)]
pub struct NotWhatItIsCalled;

impl WhatItIsCalled {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 500;

    /// Parses a name.
    ///
    /// # Errors
    /// [`NotWhatItIsCalled`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, NotWhatItIsCalled> {
        let is_name = !text.is_empty()
            && text.trim() == text
            && text.chars().count() <= Self::MAX_CHARS
            && !has_control(text);
        is_name
            .then(|| Self(text.to_owned()))
            .ok_or(NotWhatItIsCalled)
    }

    /// The name that a program gives, on one line and cut to the longest one; `None` when it says nothing.
    pub fn of(text: &str) -> Option<Self> {
        one_line(text, Self::MAX_CHARS).map(Self)
    }
}

string_value!(WhatItIsCalled, NotWhatItIsCalled);

/// What a person says of a proposal, or a program of a publication: 1 to 2000 characters after trimming, with
/// no control characters but line breaks and tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProposalWords(String);

/// The text is not what is said of a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "what is said of a proposal is 1 to 2000 characters, with no control characters but line breaks and tabs"
)]
pub struct NotProposalWords;

impl ProposalWords {
    /// The most characters.
    pub const MAX_CHARS: usize = 2000;

    /// Parses what is said, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`NotProposalWords`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, NotProposalWords> {
        written(text, Self::MAX_CHARS)
            .map(|text| Self(text.to_owned()))
            .ok_or(NotProposalWords)
    }

    /// What a program says, without the characters that are not allowed and cut to the most; `None` when it
    /// says nothing.
    pub fn of(text: &str) -> Option<Self> {
        let is_kept = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
        let kept: String = text.chars().filter(is_kept).collect();
        let cut: String = kept.trim().chars().take(Self::MAX_CHARS).collect();
        Self::parse(&cut).ok()
    }
}

string_value!(ProposalWords, NotProposalWords);
