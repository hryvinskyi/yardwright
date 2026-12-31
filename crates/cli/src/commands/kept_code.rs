//! What yw learns of the code of a working tree, and for whom it keeps it. A worktree of a pool goes
//! from one holder to the next, and what the one has not committed is not for the other: what is learned
//! under a hold is kept under the name of that hold, and deleted once the hold is over.

mod caches;
mod place;

use std::collections::BTreeSet;
use std::path::Path;

use yw_client::git_dirs::GitDirs;
use yw_client::state::WorktreeHoldRecord;
use yw_code_graph::worktree_key;
use yw_code_model::digest::Digest;

pub use caches::Caches;
pub use place::{Place, Tree};

/// A worktree of a pool whose record changes.
pub struct Changed<'a> {
    /// Where the worktree lives; none when this machine does not know it.
    pub tree: Option<&'a Path>,
    /// The hold that stood until now.
    pub before: Option<&'a WorktreeHoldRecord>,
    /// By which key what is learned of the worktree is kept, or why that cannot be said.
    pub key: Result<Option<Digest>, String>,
}

/// The key by which what is learned of the code of `tree` is kept; none when it is no worktree, as before
/// it is made and once it is gone.
///
/// # Errors
/// Why the key of a worktree cannot be said.
pub fn key_of(tree: &Path) -> Result<Option<Digest>, String> {
    // A directory that is no worktree yet would be taken for the checkout around it.
    if !GitDirs::at(tree).is_some_and(|dirs| dirs.is_linked()) {
        return Ok(None);
    }
    let key = worktree_key(tree).map_err(|error| error.to_string())?;
    Digest::parse(&key)
        .map(Some)
        .map_err(|error| error.to_string())
}

/// Deletes what was learned of the code of a worktree of a pool under every hold but the one that
/// `record` reads. What cannot be deleted or looked for is told, and nothing reads it again: it has the
/// name of another hold.
pub fn forget_earlier(
    state_base: &Path,
    changed: Changed<'_>,
    record: impl Fn() -> Option<WorktreeHoldRecord>,
    tell: &dyn Fn(&str),
) {
    if !Caches::are_kept_in(state_base) {
        return;
    }
    let Changed { tree, before, key } = changed;
    let standing = || record().and_then(|record| Place::kept_for(&record).directory());
    let (key, unknown) = match key {
        Ok(key) => (key, None),
        Err(why) => (None, Some(why)),
    };
    let written = before.and_then(|before| before.code_key);
    let keys: BTreeSet<Digest> = key.into_iter().chain(written).collect();
    for key in &keys {
        if let Err(undeleted) = Caches::of(state_base, &key.to_string()).clear(standing) {
            tell(&undeleted.to_string());
        }
    }
    if !keys.is_empty() {
        return;
    }
    // Nothing is kept under a hold before its worktree is ready.
    let is_over = before.is_some_and(|before| {
        before.reset_done && Place::kept_for(before).directory() != standing()
    });
    let gone = || "it is no worktree any more, and the record of its hold does not name the place";
    let why = unknown.or_else(|| is_over.then(gone).map(str::to_owned));
    if let (Some(tree), Some(why)) = (tree, why) {
        tell(&format!(
            "What was learned of the code of {} could not be looked for: {why}.",
            tree.display()
        ));
    }
}
