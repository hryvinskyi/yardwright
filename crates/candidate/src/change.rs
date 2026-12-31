//! A change that waits to go out, and what has to go out before it.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What a project calls a change: the number of a pull request, a branch, a tag.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ChangeName(String);

/// Why a text names no change.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "a change is called by one line of 1 to {} characters, without a space at either end",
    ChangeName::MAX_CHARS
)]
pub struct NotAName;

impl ChangeName {
    /// How long a name may be.
    pub const MAX_CHARS: usize = 200;

    /// `text` as a name.
    ///
    /// # Errors
    /// [`NotAName`] when it is empty, too long or more than a line, or begins or ends with a space.
    pub fn parse(text: impl Into<String>) -> Result<Self, NotAName> {
        let text = text.into();
        let is_name = !text.is_empty()
            && text.trim() == text
            && text.chars().count() <= Self::MAX_CHARS
            && !text.chars().any(char::is_control);
        if is_name {
            Ok(Self(text))
        } else {
            Err(NotAName)
        }
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ChangeName {
    type Error = NotAName;

    fn try_from(text: String) -> Result<Self, NotAName> {
        Self::parse(text)
    }
}

impl From<ChangeName> for String {
    fn from(name: ChangeName) -> Self {
        name.0
    }
}

impl fmt::Display for ChangeName {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(&self.0)
    }
}

/// A commit by its full name. No branch or tag stands for one: they move.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Revision(String);

/// Why a text names no commit.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("a revision is the full name of a commit: 40 or 64 digits of 0-9 and a-f")]
pub struct NotARevision;

impl Revision {
    /// How long the full names are that git gives, by the digest a repository uses.
    const LENGTHS: [usize; 2] = [40, 64];

    /// `text` as a revision.
    ///
    /// # Errors
    /// [`NotARevision`] when it is not the full name of a commit as git writes it.
    pub fn parse(text: impl Into<String>) -> Result<Self, NotARevision> {
        let text = text.into();
        let is_full = Self::LENGTHS.contains(&text.len());
        if is_full
            && text
                .bytes()
                .all(|one| matches!(one, b'0'..=b'9' | b'a'..=b'f'))
        {
            Ok(Self(text))
        } else {
            Err(NotARevision)
        }
    }

    /// The name of the commit.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Revision {
    type Error = NotARevision;

    fn try_from(text: String) -> Result<Self, NotARevision> {
        Self::parse(text)
    }
}

impl From<Revision> for String {
    fn from(revision: Revision) -> Self {
        revision.0
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(&self.0)
    }
}

/// A change, and what is known of it before anything is joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// What the project calls it.
    pub name: ChangeName,
    /// The commit that brings it.
    pub revision: Revision,
    /// What has to go out before it, or with it.
    pub needs: Vec<Need>,
    /// Whether the base holds it already.
    pub is_in_base: bool,
}

/// Something a change cannot go out without.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    /// What that is.
    pub of: Needed,
    /// Where that is known from, for a person to read.
    pub known_from: String,
}

/// What a change cannot go out without.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Needed {
    /// Another change.
    Change(ChangeName),
    /// Something that is not done and that no change brings, as a person knows it.
    Outside(String),
}
