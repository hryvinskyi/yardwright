//! The tree a run works in: a git worktree of the checkout, on a branch of its own.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_domain::run::copied::CopiedPath;
use yw_run::Workplace;

mod apart;
mod as_it_stands;
mod assembled;
mod brought_back;
mod brought_in;
mod came_in;
mod checkout;
mod cleared;
mod commits;
mod compared;
mod conflicting;
mod copied;
#[cfg(test)]
mod copied_tests;
mod elsewhere;
mod error;
mod found_before;
mod git;
mod gone_back;
mod held;
mod kept_out;
mod known_to_git;
mod let_go;
mod names;
mod obstacles;
mod opened;
mod overlooked;
mod placed;
mod published;
mod rebased;
mod released;
mod remade_merges;
#[cfg(test)]
mod remade_merges_tests;
mod remotes;
#[cfg(test)]
mod remotes_tests;
mod started;
mod taken_along;
mod taken_back;
mod turned;
mod usual_base;

pub(crate) use as_it_stands::{AsItStands, overlooked_in};
pub(crate) use assembled::Added;
pub use assembled::{Assembled, Assembly};
pub use brought_back::{Standing, branch_at};
pub use came_in::Known;
pub use commits::Obtained;
pub use conflicting::Conflicts;
pub use copied::{CopyError, NotCopied, Unfit};
pub use error::TreeError;
pub(crate) use error::without_names;
pub(crate) use git::{by_entry, git_as_committed, git_command};
use git::{common_dir, git, has_commit, run};
pub use gone_back::GoneBack;
pub use let_go::{LetGo, OnlyHere};
pub use names::named_files;
pub use obstacles::Obstacle;
pub use opened::Closed;
pub(crate) use placed::opened_in;
pub use released::ReleaseNotKnown;
pub use remade_merges::{git_version, remakes_merges};
pub use remotes::{Bases, BranchPlace, NotBeside, Remotes};
pub use started::{StartBranch, TreeStart};
pub use taken_along::Leaves;
pub use taken_back::Saved;
pub use turned::{NewFiles, Parts};
pub use usual_base::{UsualBase, usual_base};

/// The commit that `tree` stands at; none before its first one.
pub(crate) fn commit_at(tree: &Path) -> Result<Option<CommitSha>, TreeError> {
    brought_in::named(tree, "HEAD")
}

/// The trees of one checkout's runs.
#[derive(Debug, Clone)]
pub struct Trees {
    checkout: PathBuf,
    root: PathBuf,
    budget: Option<(Instant, Arc<AtomicBool>)>,
    /// What the trees get from the checkout and no commit of them takes.
    copied: Vec<CopiedPath>,
}

impl Trees {
    /// The trees of the runs of `checkout`, each a directory of `root`, which lies outside it.
    pub fn new(checkout: &Path, root: &Path) -> Self {
        Self {
            checkout: checkout.to_path_buf(),
            root: root.to_path_buf(),
            budget: None,
            copied: Vec::new(),
        }
    }

    /// Shares the run deadline and stop flag with all remote Git operations.
    #[must_use]
    pub fn with_budget(mut self, deadline: Instant, stop: Arc<AtomicBool>) -> Self {
        self.budget = Some((deadline, stop));
        self
    }

    pub(crate) fn checkout(&self) -> &Path {
        &self.checkout
    }

    pub(crate) fn time_left(&self, allowance: Duration) -> Duration {
        self.budget.as_ref().map_or(allowance, |(deadline, _)| {
            allowance.min(deadline.saturating_duration_since(Instant::now()))
        })
    }

    fn registered(&self, tree: &Path) -> Result<(), TreeError> {
        let linked = git(tree, ["rev-parse", "--path-format=absolute", "--git-dir"])?;
        let common = common_dir(tree)?;
        let expected = common_dir(&self.checkout)?;
        let directory = tree.canonicalize()?;
        if Path::new(&linked) == common
            || common != expected
            || !self
                .worktrees()?
                .iter()
                .filter_map(|path| path.canonicalize().ok())
                .any(|path| path == directory)
        {
            return Err(TreeError::WorkChanged(
                "the tree is no longer a registered linked worktree",
            ));
        }
        Ok(())
    }

    /// The git folder with the commits of the checkout, which all its worktrees share.
    pub(crate) fn shared_folder(&self) -> Result<PathBuf, TreeError> {
        common_dir(&self.checkout)
    }

    /// The folders where the work of this checkout is done: the checkout, its git directory, all its
    /// worktrees and the folder of the trees of its runs.
    pub(crate) fn places_of_work(&self) -> Result<Vec<PathBuf>, TreeError> {
        let common = common_dir(&self.checkout)?;
        let mut places = vec![self.checkout.clone(), self.root.clone(), common];
        places.extend(self.worktrees()?);
        Ok(places)
    }

    /// Every worktree of the checkout that git knows, the main one with them.
    fn worktrees(&self) -> Result<Vec<PathBuf>, TreeError> {
        let listed = git(&self.checkout, ["worktree", "list", "--porcelain", "-z"])?;
        let paths = listed.split('\0');
        let paths = paths.filter_map(|line| line.strip_prefix("worktree "));
        Ok(paths.map(PathBuf::from).collect())
    }

    /// Commits everything in `tree` that is not committed yet, but for what was copied there and the new
    /// files elsewhere that are copies of it, and answers the commit its branch is at then. A file that
    /// git tracks is committed also when it holds now what a copied file holds, and only the check before
    /// a push stops that. The repository's own hooks do not run: they can be files of the tree, which an
    /// agent may have written, and the project's checks judge the work.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot commit.
    pub fn commit(&self, tree: &Path, message: &str) -> Result<CommitSha, TreeError> {
        let places = self.stage(tree)?;
        if self.is_unsaved(tree, &places, &[])? {
            git(tree, ["commit", "--quiet", "--message", message])?;
        }
        Ok(CommitSha::parse(&git(tree, ["rev-parse", "HEAD"])?)?)
    }

    /// Commits remaining work only while the assigned branch is still checked out. A merge that yw
    /// began is undone first: half of one is no work to go on from, and its conflicts would be
    /// committed with it.
    ///
    /// # Errors
    /// The branch changed or git could not save the work.
    pub fn rescue(&self, place: &Workplace, message: &str) -> Result<CommitSha, TreeError> {
        self.undo_merge(place)?;
        self.commit(&place.tree, message)
    }

    /// Whether `tree` is exactly the commit `at`: nothing changed, added or committed since.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn is_at(&self, tree: &Path, at: &CommitSha) -> Result<bool, TreeError> {
        let head = CommitSha::parse(&git(tree, ["rev-parse", "HEAD"])?)?;
        Ok(head == *at && self.clean(tree)?)
    }

    fn clean(&self, tree: &Path) -> Result<bool, TreeError> {
        Ok(git(
            tree,
            [
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignore-submodules=none",
            ],
        )?
        .is_empty())
    }

    pub(crate) fn require_branch(&self, place: &Workplace) -> Result<(), TreeError> {
        let branch = run(&place.tree, ["symbolic-ref", "--quiet", "HEAD"])?;
        let expected = format!("refs/heads/{}\n", place.branch);
        if !branch.status.success() || branch.stdout != expected.as_bytes() {
            return Err(TreeError::WorkChanged(
                "the worktree is no longer on its assigned branch",
            ));
        }
        Ok(())
    }

    /// The commit that the tree at `place` is at.
    ///
    /// # Errors
    /// [`TreeError`] when the tree is no longer on its branch, or git cannot say.
    pub fn head(&self, place: &Workplace) -> Result<CommitSha, TreeError> {
        self.require_branch(place)?;
        Ok(CommitSha::parse(&git(&place.tree, ["rev-parse", "HEAD"])?)?)
    }

    /// Whether the repository of the tree at `place` still has `commit`.
    pub(crate) fn has(&self, place: &Workplace, commit: &CommitSha) -> Result<bool, TreeError> {
        Ok(has_commit(&place.tree, commit)?)
    }

    pub(crate) fn clean_head(&self, place: &Workplace) -> Result<CommitSha, TreeError> {
        self.require_branch(place)?;
        if !self.clean(&place.tree)? {
            // What comes with the base, or a command, can have git ignore a copied file no more. Beside
            // any other change the work may not be whole in its commits.
            let places = self.places_in(&place.tree)?;
            if !self.is_unsaved(&place.tree, &places, &["--ignore-submodules=none"])? {
                self.require_ignored(place)?;
            }
            return Err(TreeError::WorkChanged(
                "the assigned worktree has uncommitted changes",
            ));
        }
        let head = CommitSha::parse(&git(&place.tree, ["rev-parse", "HEAD"])?)?;
        if git(
            &place.tree,
            ["merge-base", head.as_str(), place.base.as_str()],
        )? != place.base.as_str()
        {
            return Err(TreeError::WorkChanged(
                "the work is no longer based on the recorded base",
            ));
        }
        Ok(head)
    }

    pub(crate) fn require_at(&self, place: &Workplace, head: &CommitSha) -> Result<(), TreeError> {
        // Nobody hears of a commit that a command made when what else it left in the tree is told first.
        if self.head(place)? != *head || self.clean_head(place)? != *head {
            return Err(TreeError::WorkChanged(
                "the assigned worktree changed commits during a stage",
            ));
        }
        Ok(())
    }

    /// What `tree` changes against `base`, committed.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn diff(
        &self,
        tree: &Path,
        base: &CommitSha,
        head: &CommitSha,
    ) -> Result<String, TreeError> {
        git(
            tree,
            [
                "diff",
                "--no-color",
                "--no-ext-diff",
                &format!("{base}..{head}"),
            ],
        )
    }

    /// Takes `tree` back to the commit `at`: whatever was changed or added since is gone. Files git
    /// ignores stay.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn restore(&self, tree: &Path, at: &CommitSha) -> Result<(), TreeError> {
        git(tree, ["reset", "--quiet", "--hard", at.as_str()])?;
        git(tree, ["clean", "--quiet", "--force", "-d"])?;
        Ok(())
    }

    /// Takes the tree at `place`, on its branch still, back to the commit `at` where an agent that was only
    /// to read it left it elsewhere, as [`Self::restore`] does.
    ///
    /// # Errors
    /// [`TreeError`] when the tree is on another branch, or git cannot.
    pub fn leave_as_found(&self, place: &Workplace, at: &CommitSha) -> Result<(), TreeError> {
        self.require_branch(place)?;
        if self.is_at(&place.tree, at)? {
            return Ok(());
        }
        self.restore(&place.tree, at)
    }

    /// Removes the tree of a run and keeps its branch. Git refuses while the tree holds work that
    /// is not committed, so none is lost.
    ///
    /// # Errors
    /// [`TreeError`] when git does not remove it.
    pub fn remove(&self, tree: &Path) -> Result<(), TreeError> {
        git(
            &self.checkout,
            [
                OsStr::new("worktree"),
                OsStr::new("remove"),
                tree.as_os_str(),
            ],
        )?;
        Ok(())
    }
}
