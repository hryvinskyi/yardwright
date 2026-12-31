//! The checkout that a command is given in, and what is said when git fails there.

use yw_client::git_dirs::GitDirs;
use yw_run_local::TreeError;

use crate::context::Context;
use crate::failure::Failure;

/// The checkout that the command was given in.
pub(super) fn checkout_around(ctx: &Context) -> Result<GitDirs, Failure> {
    GitDirs::around(&ctx.cwd)
        .ok_or_else(|| Failure::config("no_checkout", "No git checkout was found."))
}

/// That git, or the remote it asked, did not do its part.
pub(super) fn git_failed(error: &TreeError) -> Failure {
    if matches!(error, TreeError::RemoteOutOfTime) {
        return Failure::unreachable(
            "remote_out_of_time",
            "The remote did not give the commits in time.",
        );
    }
    let failed = |why: &str| format!("Git could not do its part: {why}.");
    Failure::config("git_failed", failed(&error.to_string())).telling(failed(&error.diagnostic()))
}
