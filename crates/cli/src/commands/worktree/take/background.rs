//! The preparation of a worktree that a take starts and does not wait for.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use yw_domain::worktree::WorktreeName;

use crate::commands::worktree::prepare::BACKGROUND_PREPARE;
use crate::guard::upkeep::detach;
use crate::release::program_file;

/// Starts `yw worktree prepare <name>` in the checkout, in a process of its own that outlives this one,
/// with nothing of this one's open.
///
/// # Errors
/// The program's file cannot be found, or the process cannot be started.
pub(super) fn prepare(checkout: &Path, name: &WorktreeName) -> io::Result<()> {
    let exe = program_file().map_err(|failure| io::Error::other(failure.message))?;
    let mut command = Command::new(exe);
    command
        .args(["worktree", "prepare", name.as_str()])
        .env(BACKGROUND_PREPARE, "1")
        .current_dir(checkout)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut command);
    command.spawn().map(|_| ())
}
