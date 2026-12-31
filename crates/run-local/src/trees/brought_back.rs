//! The branch of a published run, checked out again for work on the same pull request, and let go of
//! with the tree.

use std::ffi::OsStr;
use std::path::Path;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{PublicationTarget, Workplace};

use super::git::{git, has_commit, is_within, run};
use super::{TreeError, Trees};

/// Where `branch` stands in the repository of `checkout`; none when there is no such branch.
///
/// # Errors
/// [`TreeError`] when git cannot say.
pub fn branch_at(checkout: &Path, branch: &BranchName) -> Result<Option<CommitSha>, TreeError> {
    let commit = format!("refs/heads/{branch}^{{commit}}");
    let local = run(checkout, ["rev-parse", "--verify", "--quiet", &commit])?;
    match local.status.code() {
        Some(0) => {
            let commit = String::from_utf8_lossy(&local.stdout);
            Ok(Some(CommitSha::parse(commit.trim())?))
        }
        Some(1) => Ok(None),
        _ => Err(TreeError::Refused {
            command: "rev-parse".to_owned(),
            said: String::from_utf8_lossy(&local.stderr).trim().to_owned(),
        }),
    }
}

/// The pull request a run's branch is brought back for.
#[derive(Debug, Clone, Copy)]
pub struct Standing<'a> {
    /// The base branch, as the settings name it.
    pub base: &'a str,
    /// What the run published.
    pub target: &'a PublicationTarget,
    /// The commit the pull request shows: the published one, or what the forge made of it and the
    /// base.
    pub head: &'a CommitSha,
    /// The commit the run left on its branch, on top of `head`, when its work ended before it was
    /// published.
    pub kept: Option<&'a CommitSha>,
}

impl Trees {
    /// Checks the branch of a published run out again, so that its agent goes on from what the pull
    /// request holds or from the work the run itself left on top of it: in `tree`, made again where a
    /// run has one of its own, and switched to the branch where it is `prepared`.
    /// The answer names no commit that the work began from: the run knows that one.
    ///
    /// # Errors
    /// The branch holds work that the pull request does not show, the tree has changes nobody
    /// committed, is on another branch or is no worktree of this checkout, or git refuses.
    pub fn bring_back(
        &self,
        tree: &Path,
        prepared: bool,
        standing: &Standing<'_>,
    ) -> Result<Workplace, TreeError> {
        let Standing { base, target, .. } = *standing;
        self.refresh(base)?;
        let branch = target.branch.as_str();
        let destination = self.checked_destination(base, target)?;
        let published = format!("refs/heads/{branch}");
        self.fetch(&self.checkout, &destination, &published)?;
        let start = match branch_at(&self.checkout, &target.branch)? {
            Some(at) => self.start(standing, &at)?,
            None => {
                git(
                    &self.checkout,
                    ["branch", "--no-track", branch, target.head.as_str()],
                )?;
                standing.head
            }
        };
        let place = Workplace {
            tree: tree.to_path_buf(),
            branch: target.branch.clone(),
            base: self.base_in(start, base)?,
            from: None,
        };
        self.stand_on(&place, prepared, start)?;
        Ok(place)
    }

    /// Has the tree of `place` on its branch, and that at the commit `at`, which it may be behind: the
    /// run's own tree, made where there is none any more, or one that is `prepared`.
    pub(super) fn stand_on(
        &self,
        place: &Workplace,
        prepared: bool,
        at: &CommitSha,
    ) -> Result<(), TreeError> {
        let (tree, branch) = (&place.tree, place.branch.as_str());
        if prepared {
            self.registered(tree)?;
            self.require_clean(tree)?;
            git(tree, ["switch", "--quiet", branch])?;
        } else {
            self.make_again(tree, branch)?;
        }
        self.require_branch(place)?;
        self.require_clean(tree)?;
        git(tree, ["merge", "--quiet", "--ff-only", at.as_str()])?;
        self.require_at(place, at)
    }

    /// The commit `base` stands at on this machine, as it was last fetched.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn base_now(&self, base: &str) -> Result<CommitSha, TreeError> {
        let commit = format!("{base}^{{commit}}");
        let at = git(&self.checkout, ["rev-parse", "--verify", &commit])?;
        Ok(CommitSha::parse(&at)?)
    }

    /// The newest commit of `base` that `head` holds.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say, or they share none.
    pub fn base_in(&self, head: &CommitSha, base: &str) -> Result<CommitSha, TreeError> {
        let shared = git(&self.checkout, ["merge-base", head.as_str(), base])?;
        Ok(CommitSha::parse(&shared)?)
    }

    /// The newest commit of `base` as it is now that `start` holds: the commit that the forge has the branch of
    /// `target` at, or one that the run put on top of it here. [`Self::bring_back`] counts the work from there.
    ///
    /// # Errors
    /// [`TreeError`] when one of the two could not be fetched, or as for [`Self::base_in`].
    pub fn base_from(
        &self,
        base: &str,
        target: &PublicationTarget,
        start: &CommitSha,
    ) -> Result<CommitSha, TreeError> {
        self.refresh(base)?;
        self.fetch_shown(base, target, start)?;
        self.base_in(start, base)
    }

    /// Fetches the branch of `target`, which the forge has at the commit `shown`, unless that commit is here.
    pub(super) fn fetch_shown(
        &self,
        base: &str,
        target: &PublicationTarget,
        shown: &CommitSha,
    ) -> Result<(), TreeError> {
        if has_commit(&self.checkout, shown)? {
            return Ok(());
        }
        let destination = self.checked_destination(base, target)?;
        let branch = format!("refs/heads/{}", target.branch);
        self.fetch(&self.checkout, &destination, &branch)
    }

    /// Leaves the tree of `place` at its commit and on no branch: git gives a branch to one worktree
    /// at a time, and the next work on this one may be in another.
    ///
    /// # Errors
    /// [`TreeError`] when the tree is on another branch or git refuses.
    pub fn let_go_of_branch(&self, place: &Workplace) -> Result<(), TreeError> {
        self.require_branch(place)?;
        git(&place.tree, ["switch", "--quiet", "--detach"]).map(drop)
    }

    /// The commit work goes on from where the run's branch is `at` on this machine: what the pull
    /// request shows, or the run's own work on just that.
    fn start<'a>(
        &self,
        standing: &Standing<'a>,
        at: &CommitSha,
    ) -> Result<&'a CommitSha, TreeError> {
        let head = standing.head;
        if let Some(kept) = standing.kept.filter(|kept| *kept == at) {
            return Ok(kept);
        }
        if is_within(&self.checkout, at, head)? {
            return Ok(head);
        }
        Err(TreeError::WorkChanged(
            "the run's branch holds work that its pull request does not show",
        ))
    }

    /// The run's own worktree at `tree`, with `branch` checked out where there is none any more.
    pub(super) fn make_again(&self, tree: &Path, branch: &str) -> Result<(), TreeError> {
        if tree.parent() != Some(self.root.as_path()) {
            return Err(TreeError::WorkChanged(
                "the run's tree is outside the run directory",
            ));
        }
        if !tree.try_exists()? {
            let add = ["worktree", "add", "--quiet"].map(OsStr::new);
            git(
                &self.checkout,
                add.into_iter()
                    .chain([tree.as_os_str(), OsStr::new(branch)]),
            )?;
        }
        self.registered(tree)
    }

    fn require_clean(&self, tree: &Path) -> Result<(), TreeError> {
        if self.clean(tree)? {
            return Ok(());
        }
        Err(TreeError::WorkChanged(
            "the run's tree has uncommitted changes",
        ))
    }
}
