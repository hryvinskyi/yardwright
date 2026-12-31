//! Paths inside a repository.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::validated_text;

/// The longest path, in bytes.
pub const MOST_PATH_BYTES: usize = 1024;

/// The path of a file from the root of its repository, its parts joined by `/`. It has one spelling
/// and never leads out of the repository.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RelativePath(String);

/// Why a text is not the path of a file in a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PathError {
    /// There is no text.
    #[error("a path has at least one part")]
    Empty,
    /// The text is longer than [`MOST_PATH_BYTES`].
    #[error("a path is at most {MOST_PATH_BYTES} bytes long")]
    TooLong,
    /// It starts at the root of the file system.
    #[error("a path starts at the root of the repository and not with '/'")]
    Absolute,
    /// It has `.` or `..` as a part.
    #[error("a path has no part '.' or '..'")]
    Dots,
    /// Two separators stand side by side, or one stands at the end.
    #[error("a path has no empty part")]
    EmptyPart,
    /// It holds a control character.
    #[error("a path holds no control character")]
    Control,
}

/// A directory of a repository: its root, or one below it. In text and in JSON the root is the empty
/// text.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Directory(Option<RelativePath>);

impl RelativePath {
    /// Parses a path.
    ///
    /// # Errors
    /// [`PathError`] names the first rule that the text breaks.
    pub fn parse(value: &str) -> Result<Self, PathError> {
        if value.is_empty() {
            return Err(PathError::Empty);
        }
        if value.len() > MOST_PATH_BYTES {
            return Err(PathError::TooLong);
        }
        if value.starts_with('/') {
            return Err(PathError::Absolute);
        }
        if value.chars().any(char::is_control) {
            return Err(PathError::Control);
        }
        for part in value.split('/') {
            match part {
                "" => return Err(PathError::EmptyPart),
                "." | ".." => return Err(PathError::Dots),
                _ => {}
            }
        }
        Ok(Self(value.to_owned()))
    }

    /// The parts of the path, the name of the file last.
    pub fn parts(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.0.split('/')
    }

    /// The name of the file.
    pub fn file_name(&self) -> &str {
        self.0.rsplit_once('/').map_or(&self.0, |(_, name)| name)
    }

    /// The directory that holds the file.
    pub fn directory(&self) -> Directory {
        Directory(
            self.0
                .rsplit_once('/')
                .map(|(above, _)| Self(above.to_owned())),
        )
    }
}

validated_text!(RelativePath, PathError);

impl Directory {
    /// The root of the repository.
    pub const fn root() -> Self {
        Self(None)
    }

    /// The directory at a path.
    pub const fn of(path: RelativePath) -> Self {
        Self(Some(path))
    }

    /// Its path; none for the root.
    pub const fn path(&self) -> Option<&RelativePath> {
        self.0.as_ref()
    }

    /// Whether the file stands in it or below it.
    pub fn holds(&self, file: &RelativePath) -> bool {
        self.0.as_ref().is_none_or(|directory| {
            file.as_str()
                .strip_prefix(directory.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

impl TryFrom<String> for Directory {
    type Error = PathError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty() {
            return Ok(Self::root());
        }
        RelativePath::parse(&value).map(Self::of)
    }
}

impl From<Directory> for String {
    fn from(directory: Directory) -> Self {
        directory.0.map(Self::from).unwrap_or_default()
    }
}
