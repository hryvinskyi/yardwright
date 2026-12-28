//! What a copying into a tree left there when its process ended in the middle of a file.

use std::path::Path;

#[cfg(unix)]
use yw_run_local::Trees;

#[cfg(unix)]
use super::work::runs_root;
use crate::commands::worktree::take::Leftovers;

/// Clears a tree of the part of a file that a cut-off copying left in it.
#[cfg(unix)]
pub struct UnfinishedCopies {
    trees: Trees,
}

#[cfg(unix)]
impl UnfinishedCopies {
    /// For the trees of `checkout`.
    pub fn of(checkout: &Path) -> Self {
        Self {
            trees: Trees::new(checkout, &runs_root(checkout)),
        }
    }
}

#[cfg(unix)]
impl Leftovers for UnfinishedCopies {
    fn clear(&self, dir: &Path) -> Result<(), String> {
        self.trees.clear_unfinished_copy(dir).map_err(|error| {
            tracing::debug!(%error, "what a cut-off copying left could not be removed");
            error.diagnostic().into_owned()
        })
    }
}

/// Finds nothing to clear: no run works on this system, so nothing is copied into a tree.
#[cfg(not(unix))]
pub struct UnfinishedCopies;

#[cfg(not(unix))]
impl UnfinishedCopies {
    /// For the trees of a checkout.
    pub fn of(_checkout: &Path) -> Self {
        Self
    }
}

#[cfg(not(unix))]
impl Leftovers for UnfinishedCopies {
    fn clear(&self, _dir: &Path) -> Result<(), String> {
        Ok(())
    }
}
