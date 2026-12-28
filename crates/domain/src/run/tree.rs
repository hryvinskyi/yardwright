//! Where the work of a run can be looked at on its machine: the tree the run works in, and one that is
//! opened beside it for its member.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::RunReason;
use crate::commit::CommitSha;
use crate::text::{has_control, string_value};

/// Where a tree is on its machine: an absolute path. It is told to the run's member alone and kept
/// nowhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TreePath(String);

/// Why a text is no place of a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a tree is at an absolute path of 4096 bytes at most, on one line")]
pub struct TreePathError;

impl TreePath {
    /// The longest path, in bytes.
    pub const MAX_BYTES: usize = 4096;

    /// Parses a path.
    ///
    /// # Errors
    /// [`TreePathError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, TreePathError> {
        if text.starts_with('/') && text.len() <= Self::MAX_BYTES && !has_control(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(TreePathError)
        }
    }
}

string_value!(TreePath, TreePathError);

/// The trees in which a run's work can be looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunTrees {
    /// The run's own, while there is one: it works there, or will go on there.
    pub own: Option<TreePath>,
    /// The one that is opened for its member beside that.
    pub opened: OpenedTree,
}

/// The tree opened for the member of a run, at the commit its work was at and on no branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "standing", rename_all = "snake_case")]
pub enum OpenedTree {
    /// There is none, and none can be opened now.
    None {
        /// Why not, or that the removal of the last one was cut off; `None` while the run has a tree of
        /// its own.
        why: Option<RunReason>,
    },
    /// There is none, and one can be opened.
    Closed {
        /// Why the last one that was asked for did not open, that its removal was cut off, or why not
        /// all was cleaned up after the last one when it was removed.
        why: Option<RunReason>,
    },
    /// It is being made, and prepared by the project's own commands.
    Opening {
        /// Where it will be.
        path: TreePath,
    },
    /// It is there.
    Open {
        /// Where it is.
        path: TreePath,
        /// The commit it was opened at.
        at: CommitSha,
        /// Whether every command that prepares it succeeded.
        is_ready: bool,
        /// Whether it holds what is nowhere else, so that it is not removed.
        holds_changes: bool,
        /// Why it is not ready, or was not removed when that was asked.
        why: Option<RunReason>,
    },
    /// It is being removed.
    Closing {
        /// Where it was.
        path: TreePath,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_is_at_an_absolute_path_on_one_line() {
        let long = |bytes: usize| format!("/{}", "a".repeat(bytes - 1));
        for path in ["/home/alice/widgets-runs/r-1 open", &long(4096)] {
            assert_eq!(TreePath::parse(path).unwrap().as_str(), path);
        }
        for path in ["", "widgets-runs/r-1", "/home/\nalice", &long(4097)] {
            assert_eq!(TreePath::parse(path), Err(TreePathError), "{path:?}");
        }
    }
}
