//! The files of a repository that a person names while they write: which of them a machine offers, and
//! the word it picks them by. Only their names travel, and they are kept nowhere on the way.

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::paths::RelPath;
use crate::text::{has_control, string_value};

/// Files of one tree, by name, in the order the machine offers them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TreeFiles {
    names: Vec<RelPath>,
    /// Whether these are all the files that fit what was asked. Only the machine knows, so it cuts the
    /// list itself, and one beyond the bounds is refused rather than cut on the way.
    whole: bool,
}

/// Why names are not a list a machine may tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TreeFilesError {
    /// There are too many of them.
    #[error("a list of files has 5000 names at most")]
    TooMany,
    /// Together they are too long.
    #[error("the names of a list of files take 262144 bytes at most together")]
    TooLong,
}

impl TreeFiles {
    /// The most names of a list.
    pub const MAX_NAMES: usize = 5000;

    /// The most its names take together, in bytes.
    pub const MAX_BYTES: usize = 256 * 1024;

    /// The list of these names; `whole` when no file that fits what was asked is missing.
    ///
    /// # Errors
    /// [`TreeFilesError`] when there are more names than [`Self::MAX_NAMES`], or more of them than
    /// [`Self::MAX_BYTES`].
    pub fn new(names: Vec<RelPath>, whole: bool) -> Result<Self, TreeFilesError> {
        if names.len() > Self::MAX_NAMES {
            return Err(TreeFilesError::TooMany);
        }
        let bytes: usize = names.iter().map(|name| name.as_str().len()).sum();
        if bytes > Self::MAX_BYTES {
            return Err(TreeFilesError::TooLong);
        }
        Ok(Self { names, whole })
    }

    /// What is told of files that cannot be listed: no name, and that this is not all.
    pub const fn unlisted() -> Self {
        Self {
            names: Vec::new(),
            whole: false,
        }
    }
}

/// A list as it travels, before its bounds are looked at.
#[derive(Deserialize)]
struct ToldFiles {
    names: Vec<RelPath>,
    whole: bool,
}

impl<'de> Deserialize<'de> for TreeFiles {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // What serde says of a value of another shape quotes it, and that can be the name of a file.
        let told = ToldFiles::deserialize(deserializer).map_err(|_| {
            D::Error::custom("it has the 'names' of files and whether it is 'whole'")
        })?;
        Self::new(told.names, told.whole).map_err(D::Error::custom)
    }
}

/// What a person typed of the name of a file they look for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SoughtName(String);

/// Why a text is nothing to look for files by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("files are looked for by 1 to 200 characters on one line")]
pub struct SoughtNameError;

impl SoughtName {
    /// The longest text, in characters.
    pub const MAX_CHARS: usize = 200;

    /// Parses a text.
    ///
    /// # Errors
    /// [`SoughtNameError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, SoughtNameError> {
        if text.is_empty() || text.chars().count() > Self::MAX_CHARS || has_control(text) {
            Err(SoughtNameError)
        } else {
            Ok(Self(text.to_owned()))
        }
    }
}

string_value!(SoughtName, SoughtNameError);
