//! The tree a run starts in, made for it or taken from the pool: on a new branch, or on that of a pull
//! request it goes on in, from the base or from work that is there already.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;
use yw_domain::radar::{BranchName, BranchNameError, is_no_branch};
use yw_run::{RunKey, StartCommit, Workplace};

use super::brought_back::branch_at;
use super::git::{git, has_commit, run};
use super::remotes::{BranchPlace, NotBeside};
use super::{TreeError, Trees};

/// How many branches one item may have from attempts before this one.
const MOST_ATTEMPTS: u32 = 100;

/// Where the tree of a run starts.
#[derive(Debug, Clone, Copy)]
pub struct TreeStart<'a> {
    /// The base of the work, as the settings name it.
    pub base: &'a str,
    /// The branch, and the commit on it.
    pub branch: StartBranch<'a>,
    /// Whether the branch is to be pushed, so that its name must be free at the remote as well.
    pub is_pushed: bool,
}

/// The branch a run works on, and the commit it starts from there.
#[derive(Debug, Clone, Copy)]
pub enum StartBranch<'a> {
    /// A new one, which gets a number after its name when an earlier attempt left one of that name.
    Free {
        /// The name.
        name: &'a BranchName,
        /// The commit, when it is not the base.
        from: Option<&'a StartCommit>,
    },
    /// A new one of just this name, which a person chose.
    Exact {
        /// The name.
        name: &'a BranchName,
        /// The commit, when it is not the base.
        from: Option<&'a StartCommit>,
    },
    /// The one of a pull request.
    OfPull {
        /// Its name.
        name: &'a BranchName,
        /// The commit that the pull request shows.
        shown: &'a CommitSha,
    },
}

impl<'a> StartBranch<'a> {
    fn name(self) -> &'a BranchName {
        match self {
            Self::Free { name, .. } | Self::Exact { name, .. } | Self::OfPull { name, .. } => name,
        }
    }

    fn from(self) -> Option<StartCommit> {
        match self {
            Self::Free { from, .. } | Self::Exact { from, .. } => from.cloned(),
            Self::OfPull { shown, .. } => Some(StartCommit::Shown(shown.clone())),
        }
    }
}

impl Trees {
    /// Makes the tree of `run` on a new branch from `base`, brought up to date first when it is a
    /// remote's. The branch is `branch`, or that with a number after it when an earlier attempt left
    /// one. A tree already made for the run is answered as it is.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot make it.
    pub fn make(
        &self,
        run: &RunKey,
        branch: &BranchName,
        base: &str,
    ) -> Result<Workplace, TreeError> {
        let tree = self.root.join(run.as_str());
        if tree.exists() {
            let branch = BranchName::parse(&git(&tree, ["symbolic-ref", "--short", "HEAD"])?)?;
            let base = CommitSha::parse(&git(&tree, ["merge-base", "HEAD", base])?)?;
            return Ok(Workplace {
                tree,
                branch,
                base,
                from: None,
            });
        }
        let name = self.free(branch, None)?;
        let branch = StartBranch::Free {
            name: &name,
            from: None,
        };
        let start = TreeStart {
            base,
            branch,
            is_pushed: false,
        };
        let place = self.plan(tree, name.clone(), &start)?;
        self.materialize(&place, &start)?;
        Ok(place)
    }

    /// Plans the tree of `run` where `start` says, on a branch that the run can have. Save this plan
    /// before creating the tree: it changes no branch.
    ///
    /// # Errors
    /// The base, the commit or the destination could not be read, or the run cannot have the branch:
    /// [`TreeError::NoNameLeft`], [`TreeError::NameTaken`], [`TreeError::OpenElsewhere`] or
    /// [`TreeError::HasOwnCommits`].
    pub fn reserve(&self, run: &RunKey, start: &TreeStart<'_>) -> Result<Workplace, TreeError> {
        let tree = self.root.join(run.as_str());
        let branch = self.branch_to_have(start, &tree)?;
        self.plan(tree, branch, start)
    }

    fn plan(
        &self,
        tree: PathBuf,
        branch: BranchName,
        start: &TreeStart<'_>,
    ) -> Result<Workplace, TreeError> {
        self.refresh(start.base)?;
        self.placed(tree, branch, start)
    }

    /// `tree` on `branch` at the commit where the work starts.
    fn placed(
        &self,
        tree: PathBuf,
        branch: BranchName,
        start: &TreeStart<'_>,
    ) -> Result<Workplace, TreeError> {
        let from = start.branch.from();
        let base = match &from {
            Some(from) => self.base_in(from.commit(), start.base)?,
            None => self.base_now(start.base)?,
        };
        Ok(Workplace {
            tree,
            branch,
            base,
            from,
        })
    }

    /// Creates the tree that was planned at `place` for this `start`, or verifies a prior creation. One
    /// that was interrupted is gone on with.
    ///
    /// # Errors
    /// Git refused creation, the registered branch, worktree or commit differs, or the branch of a pull
    /// request cannot be had any more.
    pub fn materialize(&self, place: &Workplace, start: &TreeStart<'_>) -> Result<(), TreeError> {
        if place.tree.parent() != Some(self.root.as_path()) {
            return Err(TreeError::WorkChanged(
                "the planned tree is outside the run directory",
            ));
        }
        match start.branch {
            StartBranch::OfPull { .. } => self.go_on_in(place, false),
            StartBranch::Free { .. } | StartBranch::Exact { .. } => self.make_new(place),
        }
    }

    fn make_new(&self, place: &Workplace) -> Result<(), TreeError> {
        let (branch, at) = (&place.branch, place.start());
        // Git makes the branch first, so an attempt that was cut off can have left it without the tree.
        if !place.tree.try_exists()? && branch_at(&self.checkout, branch)?.as_ref() != Some(at) {
            git(
                &self.checkout,
                [
                    OsStr::new("worktree"),
                    OsStr::new("add"),
                    OsStr::new("--quiet"),
                    OsStr::new("--no-track"),
                    OsStr::new("-b"),
                    OsStr::new(branch.as_str()),
                    place.tree.as_os_str(),
                    OsStr::new(at.as_str()),
                ],
            )?;
        }
        self.make_again(&place.tree, branch.as_str())?;
        self.require_at(place, at)
    }

    /// Has a prepared linked worktree of this checkout where `start` says, from the refreshed base.
    /// The caller confirms the pool lease before calling this method.
    ///
    /// # Errors
    /// The worktree does not belong to this checkout or has changes, git refuses, or the run cannot
    /// have the branch, as with [`Self::reserve`].
    pub fn use_prepared(&self, tree: &Path, start: &TreeStart<'_>) -> Result<Workplace, TreeError> {
        self.registered(tree)?;
        self.refresh(start.base)?;
        if !self.clean(tree)? {
            return Err(TreeError::WorkChanged(
                "the prepared pool tree has uncommitted changes",
            ));
        }
        let place = self.placed(tree.to_path_buf(), start.branch.name().clone(), start)?;
        // An attempt that was cut off before it was written down left the tree so.
        if self.is_at(tree, place.start())? && self.require_branch(&place).is_ok() {
            return Ok(place);
        }
        let branch = self.branch_to_have(start, tree)?;
        let place = Workplace { branch, ..place };
        match start.branch {
            StartBranch::OfPull { .. } => self.go_on_in(&place, true)?,
            StartBranch::Free { .. } | StartBranch::Exact { .. } => {
                let (branch, at) = (place.branch.as_str(), place.start().as_str());
                let create = ["switch", "--quiet", "--no-track", "--create", branch, at];
                git(tree, create)?;
            }
        }
        Ok(place)
    }

    /// Brings the commit that the remote of `base` keeps under `reference`, a name in full from `refs/`
    /// on, when that is still the one that was `seen` there. No ref of the checkout changes.
    ///
    /// # Errors
    /// [`TreeError::Moved`] when it is another one or none, or git cannot bring it.
    pub fn bring_commit(
        &self,
        base: &str,
        reference: &str,
        seen: &CommitSha,
    ) -> Result<(), TreeError> {
        // Git reads more than a name where it fetches: a pattern, a place to put it, an exclusion.
        let name = reference.strip_prefix("refs/").map(BranchName::parse);
        name.unwrap_or_else(|| Err(BranchNameError::Malformed(reference.to_owned())))?;
        let destination = self.push_destination(base)?;
        let require_seen = |is_there: bool, is: Option<CommitSha>| {
            if is_there {
                return Ok(());
            }
            let seen = seen.clone();
            Err(TreeError::Moved { seen, is })
        };
        let is = self.remote_commit(&destination, reference)?;
        require_seen(is.as_ref() == Some(seen), is)?;
        self.fetch(&self.checkout, &destination, reference)?;
        if has_commit(&self.checkout, seen)? {
            return Ok(());
        }
        require_seen(false, self.remote_commit(&destination, reference)?)
    }

    /// The branch that `start` asks for, which the run can have in `tree`. Changes nothing.
    fn branch_to_have(&self, start: &TreeStart<'_>, tree: &Path) -> Result<BranchName, TreeError> {
        let is_named = |name: &BranchName| {
            if is_no_branch(name.as_str()) {
                return Err(NotBeside::NoBranch(name.clone()));
            }
            Ok(())
        };
        let goes_to = start.is_pushed.then_some(start.base);
        match start.branch {
            StartBranch::Free { name, .. } => self.free(name, goes_to),
            StartBranch::Exact { name, .. } => {
                is_named(name)?;
                self.require_free(name, goes_to)?;
                Ok(name.clone())
            }
            StartBranch::OfPull { name, shown } => {
                is_named(name)?;
                self.require_nothing_more(name, shown, tree)?;
                Ok(name.clone())
            }
        }
    }

    /// `wanted`, or the first of `wanted-2`, `wanted-3`, … that no branch has.
    fn free(
        &self,
        wanted: &BranchName,
        destination: Option<&str>,
    ) -> Result<BranchName, TreeError> {
        for attempt in 1..=MOST_ATTEMPTS {
            let name = match attempt {
                1 => wanted.clone(),
                _ => BranchName::parse(&format!("{wanted}-{attempt}"))?,
            };
            let taken = run(
                &self.checkout,
                [
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{name}"),
                ],
            )?;
            if taken.status.code() == Some(1) {
                if let Some(base) = destination
                    && self.remote_head(base, &name)?.is_some()
                {
                    continue;
                }
                return Ok(name);
            }
        }
        Err(TreeError::NoNameLeft(wanted.clone()))
    }

    /// Has the tree of `place` on the branch of a pull request that shows the commit where the work
    /// starts. A branch that is behind that goes forward to it, and one that is not here is made.
    fn go_on_in(&self, place: &Workplace, prepared: bool) -> Result<(), TreeError> {
        let (branch, shown) = (&place.branch, place.start());
        self.require_nothing_more(branch, shown, &place.tree)?;
        if branch_at(&self.checkout, branch)?.is_none() {
            let make = ["branch", "--no-track", branch.as_str(), shown.as_str()];
            git(&self.checkout, make)?;
        }
        self.stand_on(place, prepared, shown)
    }

    /// Proves that the branch `name` can be had in `tree` and holds nothing beside `shown`, which its
    /// pull request shows, or that it can be made.
    fn require_nothing_more(
        &self,
        name: &BranchName,
        shown: &CommitSha,
        tree: &Path,
    ) -> Result<(), TreeError> {
        if let Some(open) = self.open_in(name)?
            && !is_same_place(&open, tree)
        {
            return Err(TreeError::OpenElsewhere {
                branch: name.clone(),
                tree: open,
            });
        }
        let here = self.kept_under("refs/heads/")?;
        if !here.iter().any(|branch| branch == name.as_str()) {
            return Self::require_unhindered(name, &here, BranchPlace::Here);
        }
        let more = format!("{shown}..refs/heads/{name}");
        let commits = git(&self.checkout, ["rev-list", "--count", &more])?;
        match commits.parse() {
            Ok(0) => Ok(()),
            Ok(commits) => Err(TreeError::HasOwnCommits {
                branch: name.clone(),
                commits,
            }),
            Err(_) => Err(TreeError::Unreadable("how many commits a branch holds")),
        }
    }

    /// The worktree that has `branch` checked out, if one has.
    pub(super) fn open_in(&self, branch: &BranchName) -> Result<Option<PathBuf>, TreeError> {
        Ok(self.all_open_in(branch)?.into_iter().next())
    }

    /// Every worktree that has `branch` checked out: git gives it to a second one that is forced to have
    /// it. One whose directory is gone is among them for as long as git knows it.
    pub(super) fn all_open_in(&self, branch: &BranchName) -> Result<Vec<PathBuf>, TreeError> {
        let listed = git(&self.checkout, ["worktree", "list", "--porcelain", "-z"])?;
        let its_branch = format!("branch refs/heads/{branch}");
        let mut tree = None;
        let mut open = Vec::new();
        for line in listed.split('\0') {
            if let Some(path) = line.strip_prefix("worktree ") {
                tree = Some(PathBuf::from(path));
            } else if line == its_branch {
                open.extend(tree.take());
            }
        }
        Ok(open)
    }
}

pub(super) fn is_same_place(one: &Path, other: &Path) -> bool {
    // A directory that is gone is known by the one it was in.
    let found = |path: &Path| {
        let gone = || Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?));
        path.canonicalize().ok().or_else(gone)
    };
    one == other || matches!((found(one), found(other)), (Some(one), Some(other)) if one == other)
}
