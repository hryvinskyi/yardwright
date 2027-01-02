//! What a place for commands beside this machine is called.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The name by which a command says where it runs: 1 to 40 lowercase letters, digits and `-`, a letter or a
/// digit first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ExecutorName(String);

/// A text that is no such name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "'{0}' is no name of an executor: it has 1 to 40 lowercase letters, digits and '-', and begins with a \
     letter or a digit"
)]
pub struct ExecutorNameError(String);

impl ExecutorName {
    /// Its text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ExecutorName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<ExecutorName> for String {
    fn from(name: ExecutorName) -> Self {
        name.0
    }
}

impl TryFrom<String> for ExecutorName {
    type Error = ExecutorNameError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        let letter = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        let fits = name.starts_with(letter)
            && name.len() <= 40
            && name.chars().all(|c| letter(c) || c == '-');
        if fits {
            Ok(Self(name))
        } else {
            Err(ExecutorNameError(name))
        }
    }
}
