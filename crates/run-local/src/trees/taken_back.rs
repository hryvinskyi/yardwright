//! A tree that commands may change once all its work is in a commit, taken back to that commit.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;

use super::git::{answered, git, run};
use super::{TreeError, Trees};

/// Where a tree stands all of whose work is in a commit.
#[derive(Debug)]
pub struct Saved {
    at: CommitSha,
    /// The ref of its branch; none for a tree on no branch.
    branch: Option<Vec<u8>>,
}

impl Trees {
    /// Where `tree` stands when its commit holds all that is in it, but for what git ignores, what was
    /// copied there and every new file elsewhere that is a copy of it. None when something would be lost with
    /// the tree: a new file with bytes that the commit holds too is work and no copy. What was copied and
    /// offered to git since is taken out of the index, so that it does not count as work.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn saved_at(&self, tree: &Path) -> Result<Option<Saved>, TreeError> {
        let places = self.places_in(tree)?;
        if !places.is_empty() {
            self.unstage(tree, &places)?;
        }
        if self.is_unsaved(tree, &places, &["--ignore-submodules=none"])? {
            return Ok(None);
        }
        Ok(Some(Saved {
            at: CommitSha::parse(&git(tree, ["rev-parse", "HEAD"])?)?,
            branch: branch_of(tree)?,
        }))
    }

    /// Takes `tree`, and the branch it was on, back to where it was `saved`, without all that was
    /// changed, committed or put there since, and without the copies that git takes for new; the files git
    /// ignores stay, copies too. A branch that was checked out there since stays where it is.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn take_back(&self, tree: &Path, saved: &Saved) -> Result<(), TreeError> {
        let at = saved.at.as_str();
        if branch_of(tree)? != saved.branch {
            git(tree, ["checkout", "--quiet", "--force", "--detach", at])?;
            if let Some(branch) = &saved.branch {
                // The branch itself, also when it was made to stand for another one since.
                let put = ["update-ref", "--no-deref"].map(OsStr::new);
                let put = put
                    .into_iter()
                    .chain([OsStr::from_bytes(branch), at.as_ref()]);
                git(tree, put)?;
            }
        }
        git(tree, ["reset", "--quiet", "--hard", at])?;
        // Once more forced, it removes a repository too that was made within the tree.
        git(tree, ["clean", "--quiet", "-ffd"]).map(drop)
    }

    /// Takes `tree` and the `branch` in it back to the commit `at`. The commit they stood at until then;
    /// none when the tree holds what no commit does, which changes nothing.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn put_branch_back(
        &self,
        tree: &Path,
        branch: &BranchName,
        at: &CommitSha,
    ) -> Result<Option<CommitSha>, TreeError> {
        let Some(stands) = self.saved_at(tree)? else {
            return Ok(None);
        };
        let back = Saved {
            at: at.clone(),
            branch: Some(format!("refs/heads/{branch}").into_bytes()),
        };
        self.take_back(tree, &back)?;
        Ok(Some(stands.at))
    }
}

fn branch_of(tree: &Path) -> Result<Option<Vec<u8>>, TreeError> {
    let branch = run(tree, ["symbolic-ref", "--quiet", "HEAD"])?;
    if branch.status.code() == Some(1) {
        return Ok(None);
    }
    let name = answered("symbolic-ref", branch)?;
    Ok(Some(name.trim_ascii_end().to_vec()))
}
