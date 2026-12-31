//! Whether work conflicts with its base as that is now, and in which files, told without a tree.

use yw_domain::commit::CommitSha;
use yw_domain::run::tree_files::TreeFiles;

use super::git::has_commit;
use super::names::{cut, offered};
use super::remade_merges::{Made, merging_in_a_tree, remakes_merges};
use super::{TreeError, Trees};

/// What becomes of work when its base is merged into it.
#[derive(Debug, PartialEq, Eq)]
pub enum Conflicts {
    /// They merge cleanly.
    None,
    /// They conflict in files. The list is not whole when there are others that no person is offered.
    In(TreeFiles),
    /// They conflict, and Git names no file: a folder of the one went to two places in the other.
    Unnamed,
    /// The Git of this machine is too old to say it: see [`remakes_merges`].
    CannotSay,
}

impl Trees {
    /// Whether the checkout has `commit`.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn knows(&self, commit: &CommitSha) -> Result<bool, TreeError> {
        Ok(has_commit(self.checkout(), commit)?)
    }

    /// What becomes of the work at the commit `own` when `base`, brought up to date first when it is a
    /// remote's, is merged into it in a run's tree. No tree and no branch of the checkout changes.
    ///
    /// # Errors
    /// [`TreeError`] when the base cannot be read, the checkout does not have the commit, or the run's
    /// time is up.
    pub fn conflicts(&self, own: &CommitSha, base: &str) -> Result<Conflicts, TreeError> {
        if !remakes_merges()? {
            return Ok(Conflicts::CannotSay);
        }
        self.refresh(base)?;
        let brought = self.base_now(base)?;
        let names = ["--name-only", "-z"];
        let merge = merging_in_a_tree(self.checkout(), &names, own, &brought);
        let merged = self.within_budget(merge, "merge-tree")?;
        Ok(match Made::of(&merged)? {
            Made::Whole(_) => Conflicts::None,
            Made::Conflicting(files) => conflicts_in(files),
        })
    }
}

/// The conflicts in the files that Git `named`, each ended by a zero byte.
fn conflicts_in(named: &[u8]) -> Conflicts {
    let named = named.split(|byte| *byte == 0);
    let named: Vec<&[u8]> = named.filter(|file| !file.is_empty()).collect();
    if named.is_empty() {
        return Conflicts::Unnamed;
    }
    let files: Vec<_> = named.iter().filter_map(|file| offered(file)).collect();
    let are_all = files.len() == named.len();
    Conflicts::In(cut(files, are_all).unwrap_or_else(TreeFiles::unlisted))
}
