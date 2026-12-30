//! Whether the work of a run conflicts with its base, and in which files.

use serde::{Deserialize, Serialize};

use super::RunReason;
use super::tree_files::TreeFiles;

/// What becomes of the work of a run when its base, as it is now, is merged into it. Reckoning it
/// changes no branch and no tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "standing", rename_all = "snake_case")]
pub enum BaseConflicts {
    /// It is being reckoned; the next answer may tell.
    Reckoning,
    /// They merge cleanly.
    None,
    /// They conflict in files.
    InFiles {
        /// Those that can be named. The list is not whole when others cannot be.
        files: TreeFiles,
    },
    /// They conflict, and Git names no file: a directory was renamed on both sides, for one.
    Unnamed,
    /// It cannot be reckoned there.
    Unknown {
        /// Why.
        why: RunReason,
    },
}
