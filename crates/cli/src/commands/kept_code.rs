//! What yw learns of the code of a working tree, and for whom it keeps it. A worktree of a pool goes
//! from one holder to the next, and what the one has not committed is not for the other: what is learned
//! under a hold is kept under the name of that hold, and deleted once the hold is over.

mod caches;
mod place;

use std::path::Path;

use yw_client::git_dirs::GitDirs;
use yw_client::state::WorktreeHoldRecord;
use yw_code_graph::worktree_key;

pub use caches::Caches;
pub use place::{Place, Tree};

/// Deletes what was learned of the code of `tree`, a worktree of a pool, under every hold but the one
/// that `record` reads. What cannot be deleted is told, and nothing reads it again: it has the name of
/// another hold.
pub fn forget_earlier(
    state_base: &Path,
    tree: &Path,
    record: impl FnOnce() -> Option<WorktreeHoldRecord>,
    tell: &dyn Fn(&str),
) {
    if !Caches::are_kept_in(state_base) {
        return;
    }
    // A directory that is no worktree yet would be taken for the checkout around it.
    if !GitDirs::at(tree).is_some_and(|dirs| dirs.is_linked()) {
        return;
    }
    let key = match worktree_key(tree) {
        Ok(key) => key,
        Err(error) => {
            tell(&format!(
                "What was learned of the code of {} could not be looked for: {error}.",
                tree.display()
            ));
            return;
        }
    };
    let standing = || record().and_then(|record| Place::kept_for(&record).directory());
    if let Err(undeleted) = Caches::of(state_base, &key).clear(standing) {
        tell(&undeleted.to_string());
    }
}
