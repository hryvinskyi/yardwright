//! A tree opened for a person beside the run's own: at a commit and on no branch, since git gives a
//! branch to one worktree at a time and the run may need its own again.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;

use super::checkout::{Checkout, repositories_in};
use super::git::git;
use super::{TreeError, Trees};

/// What became of a tree that was to be closed.
#[derive(Debug, PartialEq, Eq)]
pub enum Closed {
    /// It is gone. Its files are in these places where the system does not delete them.
    Gone(Vec<PathBuf>),
    /// It holds something that would be gone with it, and is where it was.
    Stays,
}

impl Trees {
    /// Makes a tree at the commit `at` in `tree`, on no branch.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot make it: something else is there, or the commit is not.
    pub fn open(&self, tree: &Path, at: &CommitSha) -> Result<(), TreeError> {
        self.clear_away(tree);
        git(
            &self.checkout,
            [
                OsStr::new("worktree"),
                OsStr::new("add"),
                OsStr::new("--quiet"),
                OsStr::new("--detach"),
                tree.as_os_str(),
                OsStr::new(at.as_str()),
            ],
        )?;
        self.registered(tree)
    }

    /// Removes `tree`, opened for a person at the commit `at`. It leaves its place first, so nobody
    /// finds a part of it there or saves anything in it any more, and is looked at once it has: a file
    /// may have been saved in it until then. Only then do its files get a place from which they are
    /// deleted, so whoever finds them there knows that nobody needs them.
    ///
    /// # Errors
    /// [`TreeError`] when git keeps the tree, as one that somebody locked. It is where it was then,
    /// unless it is [`TreeError::NotPutBack`].
    pub fn close(&self, tree: &Path, at: &CommitSha) -> Result<Closed, TreeError> {
        let checkout = Checkout::of(tree)?;
        let leaving = leaving(tree);
        fs::rename(tree, &leaving).map_err(TreeError::NotMoved)?;
        let looked = self.would_lose(checkout.moved_to(&leaving), at);
        if !matches!(looked, Ok(false)) {
            self.put_back(tree)?;
            return looked.map(|_| Closed::Stays);
        }
        let closed = free_place_beside(tree);
        if let Err(error) = fs::rename(&leaving, &closed) {
            self.put_back(tree)?;
            return Err(TreeError::NotMoved(error));
        }
        if let Err(error) = self.remove(tree) {
            move_back(closed, &leaving)?;
            self.put_back(tree)?;
            return Err(error);
        }
        self.clear_away(tree);
        Ok(Closed::Gone(self.left_of(tree)))
    }

    /// Whether `tree` left its place to be closed and is not looked at yet: the process that closes it
    /// is at it, or ended before it was done.
    pub fn is_leaving(&self, tree: &Path) -> bool {
        leaving(tree).is_dir()
    }

    /// Puts `tree` back in its place when it [left it](Self::is_leaving). For whoever knows that no
    /// process closes it.
    ///
    /// # Errors
    /// [`TreeError::NotPutBack`] when something else is there by now.
    pub fn put_back(&self, tree: &Path) -> Result<(), TreeError> {
        if self.is_leaving(tree) {
            move_back(leaving(tree), tree)?;
        }
        Ok(())
    }

    /// Deletes what is left beside its place of trees that were opened in `tree` and closed.
    pub fn clear_away(&self, tree: &Path) {
        for aside in self.left_of(tree) {
            if let Err(error) = fs::remove_dir_all(&aside) {
                tracing::debug!(%error, "the files of a closed tree could not all be deleted");
            }
        }
    }

    /// Where files are that could not be deleted of trees that were opened in `tree` and closed.
    pub fn left_of(&self, tree: &Path) -> Vec<PathBuf> {
        closed_beside(tree)
    }

    /// Clears away what is left of a tree whose making was cut off. Nobody worked in it yet.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn discard(&self, tree: &Path) -> Result<(), TreeError> {
        git(
            &self.checkout,
            [
                OsStr::new("worktree"),
                OsStr::new("remove"),
                // Once for what is in it, once more for the lock git has on a tree it is making.
                OsStr::new("--force"),
                OsStr::new("--force"),
                tree.as_os_str(),
            ],
        )
        .map(drop)
    }

    /// Whether something would be gone with `tree`, opened at the commit `at`: a file that was changed
    /// or added, or a commit that no branch or tag holds; in a submodule, whose repository goes with
    /// the tree also when its files are not there, one that neither its remote has nor the project
    /// itself, as the commit it was opened at. What git ignores does not count.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn holds_changes(&self, tree: &Path, at: &CommitSha) -> Result<bool, TreeError> {
        self.would_lose(Checkout::of(tree)?, at)
    }

    /// Whether something would be gone with `tree`, the tree of a run whose work is at the commit `at`:
    /// what [`Self::holds_changes`] counts, but for what [was copied](Self::saved_at) into it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn holds_work(&self, tree: &Path, at: &CommitSha) -> Result<bool, TreeError> {
        Ok(self.saved_at(tree)?.is_none() || self.would_lose_commits(Checkout::of(tree)?, at)?)
    }

    fn would_lose(&self, tree: Checkout, at: &CommitSha) -> Result<bool, TreeError> {
        Ok(!tree.is_clean()? || self.would_lose_commits(tree, at)?)
    }

    /// Whether a commit would be gone with `tree`, or a file that was changed in a submodule of it.
    fn would_lose_commits(&self, tree: Checkout, at: &CommitSha) -> Result<bool, TreeError> {
        let head = tree.git(&["rev-parse", "HEAD"])?;
        if head != at.as_str() {
            let named = git(
                &self.checkout,
                [
                    "for-each-ref",
                    "--count=1",
                    "--format=%(refname)",
                    "--contains",
                    &head,
                ],
            )?;
            if named.is_empty() {
                return Ok(true);
            }
        }
        let mut submodules = tree.submodules()?;
        let mut repositories = Vec::new();
        repositories_in(&tree.repository.join("modules"), &mut repositories)?;
        if submodules.is_empty() && repositories.is_empty() {
            return Ok(false);
        }
        // What the project has its submodules at, and those have theirs at.
        let mut known = tree.recorded_in(&BTreeSet::from([at.to_string()]))?;
        let mut looked_at = Vec::new();
        while let Some(submodule) = submodules.pop() {
            if !submodule.is_clean()? || submodule.has_unsent(&known)? {
                return Ok(true);
            }
            known.extend(submodule.recorded_in(&known)?);
            submodules.extend(submodule.submodules()?);
            looked_at.push(submodule.repository);
        }
        repositories.retain(|repository| !looked_at.contains(repository));
        for repository in repositories {
            let files = repository.clone();
            let without_files = Checkout { repository, files };
            if without_files.has_unsent(&known)? {
                return Ok(true);
            }
            known.extend(without_files.recorded_in(&known)?);
        }
        Ok(false)
    }
}

/// Where a tree is while it is looked at for the last time.
fn leaving(tree: &Path) -> PathBuf {
    let name = tree.file_name().unwrap_or_default().to_string_lossy();
    tree.with_file_name(format!("{name}-closing"))
}

fn move_back(files: PathBuf, to: &Path) -> Result<(), TreeError> {
    fs::rename(&files, to).map_err(|error| TreeError::NotPutBack { files, error })
}

/// How the place begins that the files of a tree have once it is closed.
fn aside(tree: &Path) -> String {
    let name = tree.file_name().unwrap_or_default().to_string_lossy();
    format!("{name}-closed-")
}

/// A place beside `tree` where nothing is.
fn free_place_beside(tree: &Path) -> PathBuf {
    let mut number = 1_u32;
    loop {
        let place = tree.with_file_name(format!("{}{number}", aside(tree)));
        if fs::symlink_metadata(&place).is_err() {
            return place;
        }
        number = number.saturating_add(1);
    }
}

/// The places beside `tree` that the files of closed trees have.
fn closed_beside(tree: &Path) -> Vec<PathBuf> {
    let beginning = aside(tree);
    let is_closed = |name: &OsStr| {
        let number = name
            .to_str()
            .and_then(|name| name.strip_prefix(&*beginning));
        number.is_some_and(|number| number.parse::<u32>().is_ok())
    };
    let beside = tree.parent().and_then(|dir| fs::read_dir(dir).ok());
    beside
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| is_closed(&entry.file_name()))
        .map(|entry| entry.path())
        .collect()
}
