//! What a document is to those who rely on it.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::path::{DocumentPath, DocumentPathError, compared};
use crate::text::has_control;

/// The longest name or value of a field in a rule, in characters.
const LONGEST_WORDS: usize = 100;

/// What is expected of a document while the project goes on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DocumentRole {
    /// It says how things are, and is changed when they change.
    #[default]
    Living,
    /// It says what was decided and why. Another decision takes its place.
    Decision,
    /// It says what was done, and stays as it was written.
    Journal,
}

/// Which documents have a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleRule {
    /// What tells them.
    pub sign: RoleSign,
    /// The role.
    pub role: DocumentRole,
}

/// What tells that a document has a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoleSign {
    /// It lies in the folder or below.
    Folder(DocumentPath),
    /// The field of its metadata has the value, alone or among others.
    Field {
        /// The name of the field.
        name: String,
        /// The value.
        value: String,
    },
}

/// Why what is written of a role is no rule.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RoleRuleError {
    /// It names no sign, more than one, or a field without its value.
    #[error("a role is told by folder, or by field and value")]
    Sign,
    /// The folder is no path.
    #[error("folder: {0}")]
    Folder(#[source] DocumentPathError),
    /// A name or a value of a field is empty, too long, or not on one line.
    #[error("\"{0}\" is not 1 to {most} characters on one line", most = LONGEST_WORDS)]
    Words(String),
}

impl RoleSign {
    /// Parses what is written: either the folder, or the field and its value.
    ///
    /// # Errors
    /// [`RoleRuleError`] for what is wrong with it.
    pub fn parse(
        folder: Option<&str>,
        field: Option<&str>,
        value: Option<&str>,
    ) -> Result<Self, RoleRuleError> {
        match (folder, field, value) {
            (Some(folder), None, None) => DocumentPath::parse(folder)
                .map(Self::Folder)
                .map_err(RoleRuleError::Folder),
            (None, Some(name), Some(value)) => Ok(Self::Field {
                name: words(name)?,
                value: words(value)?,
            }),
            (_, _, _) => Err(RoleRuleError::Sign),
        }
    }

    /// Whether the document at `path` has the sign; `says` tells whether a field of its metadata, named
    /// first, has a value.
    pub fn is_of(&self, path: &DocumentPath, says: impl Fn(&str, &str) -> bool) -> bool {
        match self {
            Self::Folder(folder) => {
                let folder = compared(folder.as_str());
                let behind = path.key();
                let behind = behind.as_str().strip_prefix(&folder);
                behind.is_some_and(|behind| behind.starts_with('/'))
            }
            Self::Field { name, value } => says(name, value),
        }
    }
}

fn words(text: &str) -> Result<String, RoleRuleError> {
    let words = text.trim();
    if words.is_empty() || words.chars().count() > LONGEST_WORDS || has_control(words) {
        return Err(RoleRuleError::Words(text.to_owned()));
    }
    Ok(words.to_owned())
}
