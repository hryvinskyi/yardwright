//! The names a graph is told by: languages, ecosystems, repositories, builds, adapters and paths.

mod path;
#[cfg(test)]
mod path_tests;
mod words;

pub use path::{Directory, MOST_PATH_BYTES, PathError, RelativePath};
pub use words::{Sought, sought, words_in};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::validated_text;

/// The longest name, in bytes.
const MOST_NAME_BYTES: usize = 100;

/// The longest id of a build, in characters.
const MOST_BUILD_CHARACTERS: usize = 200;

/// Why a text is not a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NameError {
    /// The text breaks the rules of a name.
    #[error("a name is 1 to 100 characters: lowercase letters, digits, '-', '_' and '.'")]
    Name,
    /// The text breaks the rules of a build's id.
    #[error("the id of a build is 1 to 200 characters and holds no control character")]
    Build,
}

fn name(value: &str) -> Result<String, NameError> {
    let allowed = |byte: u8| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
    };
    if value.is_empty() || value.len() > MOST_NAME_BYTES || !value.bytes().all(allowed) {
        return Err(NameError::Name);
    }
    Ok(value.to_owned())
}

/// A programming language, by a lowercase name such as `rust`.
///
/// The set is open: an adapter may bring a language that this crate has no word for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Language(String);

impl Language {
    /// Parses a language's name.
    ///
    /// # Errors
    /// [`NameError::Name`] when the text breaks the rules of a name.
    pub fn parse(value: &str) -> Result<Self, NameError> {
        name(value).map(Self)
    }

    /// Rust.
    pub fn rust() -> Self {
        Self("rust".to_owned())
    }

    /// PHP.
    pub fn php() -> Self {
        Self("php".to_owned())
    }

    /// TypeScript, with and without JSX.
    pub fn typescript() -> Self {
        Self("typescript".to_owned())
    }

    /// JavaScript.
    pub fn javascript() -> Self {
        Self("javascript".to_owned())
    }

    /// Python.
    pub fn python() -> Self {
        Self("python".to_owned())
    }

    /// A text that no adapter reads.
    pub fn text() -> Self {
        Self("text".to_owned())
    }
}

validated_text!(Language, NameError);

/// A world of packages with one kind of manifest, by a lowercase name such as `cargo`.
///
/// The set is open, as that of languages is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Ecosystem(String);

impl Ecosystem {
    /// Parses an ecosystem's name.
    ///
    /// # Errors
    /// [`NameError::Name`] when the text breaks the rules of a name.
    pub fn parse(value: &str) -> Result<Self, NameError> {
        name(value).map(Self)
    }

    /// Packages of Cargo.
    pub fn cargo() -> Self {
        Self("cargo".to_owned())
    }

    /// Packages of Composer.
    pub fn composer() -> Self {
        Self("composer".to_owned())
    }

    /// Packages of npm and of the tools that read its manifest.
    pub fn npm() -> Self {
        Self("npm".to_owned())
    }

    /// Distributions of Python.
    pub fn python() -> Self {
        Self("python".to_owned())
    }
}

validated_text!(Ecosystem, NameError);

/// The id of a repository inside its project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RepositoryId(String);

impl RepositoryId {
    /// Parses a repository's id.
    ///
    /// # Errors
    /// [`NameError::Name`] when the text breaks the rules of a name.
    pub fn parse(value: &str) -> Result<Self, NameError> {
        name(value).map(Self)
    }

    /// The repository of a graph that a test makes up.
    #[cfg(any(test, feature = "fakes"))]
    pub(crate) fn made_up() -> Self {
        Self("widgets".to_owned())
    }
}

validated_text!(RepositoryId, NameError);

/// The id of a program outside that answers questions of code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AdapterId(String);

impl AdapterId {
    /// Parses an adapter's id.
    ///
    /// # Errors
    /// [`NameError::Name`] when the text breaks the rules of a name.
    pub fn parse(value: &str) -> Result<Self, NameError> {
        name(value).map(Self)
    }
}

validated_text!(AdapterId, NameError);

/// What a build calls itself: one configuration of a repository that an indexer or a test run saw,
/// such as `linux, all features`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BuildId(String);

impl BuildId {
    /// Parses a build's id: any printable text of 1 to 200 characters.
    ///
    /// # Errors
    /// [`NameError::Build`] when the text is empty, too long or holds a control character.
    pub fn parse(value: &str) -> Result<Self, NameError> {
        if value.is_empty()
            || value.chars().count() > MOST_BUILD_CHARACTERS
            || value.chars().any(char::is_control)
        {
            return Err(NameError::Build);
        }
        Ok(Self(value.to_owned()))
    }
}

validated_text!(BuildId, NameError);
