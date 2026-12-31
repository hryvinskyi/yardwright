//! The files that git does not keep and the trees of runs still need, as a person names them: by their
//! paths in the checkout, from which each tree gets a copy.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::{has_control, hides_or_breaks, string_value, without_hidden};

/// The path of a file or a folder to copy, from the top of the checkout and with `/` between its parts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CopiedPath(String);

/// Why nothing is copied by a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopiedPathError {
    /// It says nothing.
    #[error("it is empty")]
    Empty,
    /// It is longer than any path a person writes.
    #[error("it is longer than {} bytes", CopiedPath::MAX_BYTES)]
    Long,
    /// It begins at the top of the disk.
    #[error("it begins with '/', and a path goes from the top of the checkout")]
    Absolute,
    /// It has a character that parts names on another system, or that nobody sees.
    #[error("it has a '\\', a ':' or a character that is not shown")]
    Character,
    /// It leads elsewhere than it reads, or could.
    #[error("it has '.', '..' or nothing between two '/' or at an end")]
    Part,
    /// It leads to where git keeps its own.
    #[error("it leads into git's own directory")]
    GitsOwn,
}

impl CopiedPath {
    /// The longest path, in bytes.
    pub const MAX_BYTES: usize = 1024;

    /// Parses a path. Whether anything is there is for the machine to say.
    ///
    /// # Errors
    /// [`CopiedPathError`] with the rule it breaks.
    pub fn parse(text: &str) -> Result<Self, CopiedPathError> {
        if text.is_empty() {
            return Err(CopiedPathError::Empty);
        }
        if text.len() > Self::MAX_BYTES {
            return Err(CopiedPathError::Long);
        }
        if text.starts_with('/') {
            return Err(CopiedPathError::Absolute);
        }
        if has_control(text) || text.contains(|c| matches!(c, '\\' | ':') || hides_or_breaks(c)) {
            return Err(CopiedPathError::Character);
        }
        let path = Self(text.to_owned());
        if path.parts().any(|part| matches!(part, "" | "." | "..")) {
            return Err(CopiedPathError::Part);
        }
        if path.parts().any(is_gits_own) {
            return Err(CopiedPathError::GitsOwn);
        }
        Ok(path)
    }

    /// The names on the way to it and its own.
    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }
}

string_value!(CopiedPath, CopiedPathError);

/// Whether some system opens git's own directory by `name`: disks differ in how they take letter case,
/// characters that are not shown, dots and spaces at the end, and what follows a `:`.
pub fn is_gits_own(name: &str) -> bool {
    let name = name.split([':', '\\']).next().unwrap_or_default();
    let name = without_hidden(name);
    let name = name.trim_end_matches(['.', ' ']);
    [".git", "git~1"]
        .iter()
        .any(|own| name.eq_ignore_ascii_case(own))
}

/// Everything that is copied into a tree, in the order the person named it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>", into = "Vec<String>")]
pub struct CopiedPaths(Vec<CopiedPath>);

/// Why a list of paths is none to copy by.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CopiedPathsError {
    /// It is longer than any person needs.
    #[error("it names {} paths at most", CopiedPaths::MAX)]
    Many,
    /// Nothing is copied by one of its rows.
    #[error("{row:?} cannot be copied: {why}")]
    Path {
        /// The row.
        row: String,
        /// The rule it breaks.
        why: CopiedPathError,
    },
    /// Two rows are the same.
    #[error("it names \"{0}\" twice")]
    Twice(CopiedPath),
}

impl CopiedPaths {
    /// The most paths of a list.
    pub const MAX: usize = 50;

    /// Parses a list.
    ///
    /// # Errors
    /// [`CopiedPathsError`] naming the first row that breaks a rule.
    pub fn parse(rows: Vec<String>) -> Result<Self, CopiedPathsError> {
        if rows.len() > Self::MAX {
            return Err(CopiedPathsError::Many);
        }
        let mut named = BTreeSet::new();
        let mut paths = Vec::with_capacity(rows.len());
        for row in rows {
            let path = match CopiedPath::parse(&row) {
                Ok(path) => path,
                Err(why) => return Err(CopiedPathsError::Path { row, why }),
            };
            if !named.insert(path.clone()) {
                return Err(CopiedPathsError::Twice(path));
            }
            paths.push(path);
        }
        Ok(Self(paths))
    }

    /// Whether nothing is copied.
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The paths.
    pub fn iter(&self) -> impl Iterator<Item = &CopiedPath> {
        self.0.iter()
    }

    /// Takes out every path that `stays` does not hold for.
    pub fn retain(&mut self, stays: impl FnMut(&CopiedPath) -> bool) {
        self.0.retain(stays);
    }
}

impl TryFrom<Vec<String>> for CopiedPaths {
    type Error = CopiedPathsError;

    fn try_from(rows: Vec<String>) -> Result<Self, Self::Error> {
        Self::parse(rows)
    }
}

impl From<CopiedPaths> for Vec<String> {
    fn from(paths: CopiedPaths) -> Self {
        paths.0.into_iter().map(String::from).collect()
    }
}
