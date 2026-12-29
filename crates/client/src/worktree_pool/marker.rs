//! The mark of a worktree of a pool that was prepared, in the git directory of that worktree.

use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use yw_domain::worktree::WorktreeName;

use crate::git_dirs::GitDirs;
use crate::paths::{own_dir, plain};

/// Where a pool worktree's mark lives, from its own git directory, as the program names the file
/// when it has none to point at.
pub const MARKER_FILE: &str = "yw/pool-worktree.toml";

/// The name of the mark, in the program's directory of a worktree's git directory.
const MARKER_NAME: &str = "pool-worktree.toml";

/// What the mark of a pool worktree says about it: the checkout that lends it and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolWorktree {
    /// The checkout whose pool the worktree belongs to, absolute.
    pub checkout: PathBuf,
    /// The worktree's name in that pool.
    pub name: WorktreeName,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MarkerFile {
    pool_worktree: MarkerTable,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MarkerTable {
    checkout: String,
    name: String,
}

/// The file of the mark of the work tree `dirs` describes, in the program's directory in use of
/// its git directory.
pub fn marker_file(dirs: &GitDirs) -> PathBuf {
    own_dir(dirs.git_dir()).join(MARKER_NAME)
}

/// The mark of the work tree `dirs` describes; `None` when it has none, or one that cannot be read
/// as a mark.
pub fn read_marker(dirs: &GitDirs) -> Option<PoolWorktree> {
    let text = fs::read_to_string(marker_file(dirs)).ok()?;
    let file: MarkerFile = toml::from_str(&text).ok()?;
    let checkout = PathBuf::from(file.pool_worktree.checkout);
    if !checkout.is_absolute() {
        return None;
    }
    let name = WorktreeName::parse(&file.pool_worktree.name).ok()?;
    Some(PoolWorktree { checkout, name })
}

/// Marks the work tree `dirs` describes as the prepared worktree `mark` names, the checkout written
/// in its ordinary spelling. Written beside the file into one made afresh, whatever lay at that
/// name removed first, then renamed over it.
///
/// # Errors
/// The file system's failure.
pub fn write_marker(dirs: &GitDirs, mark: &PoolWorktree) -> io::Result<()> {
    let path = marker_file(dirs);
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    fs::create_dir_all(dir)?;
    let file = MarkerFile {
        pool_worktree: MarkerTable {
            checkout: plain(&mark.checkout).to_string_lossy().into_owned(),
            name: mark.name.to_string(),
        },
    };
    let text = toml::to_string(&file).map_err(io::Error::other)?;
    let mut temp = tempfile::Builder::new().prefix(".yw-").tempfile_in(dir)?;
    temp.write_all(text.as_bytes())?;
    temp.persist(&path).map_err(|error| error.error)?;
    Ok(())
}
