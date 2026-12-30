//! The tree a run works in: a git worktree of the checkout, on a branch of its own.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use thiserror::Error;

use yw_domain::commit::{CommitSha, CommitShaError};
use yw_domain::radar::{BranchName, BranchNameError};
use yw_domain::run::copied::CopiedPaths;
use yw_run::{Bringing, PublicationTarget, RunKey, Workplace};

use crate::supervise::{CaptureError, NEVER, capture};

mod brought_back;
mod brought_in;
mod cleared;
mod compared;
mod copied;
#[cfg(test)]
mod copied_tests;
mod elsewhere;
mod found_before;
mod gone_back;
mod kept_out;
mod known_to_git;
mod names;
mod obstacles;
mod opened;
mod placed;
mod published;
mod remade_merges;
mod remotes;
mod taken_back;

pub use brought_back::{Standing, branch_at};
use copied::the_first;
pub use copied::{CopyError, NotCopied, Unfit};
pub use gone_back::GoneBack;
pub use names::named_files;
pub use obstacles::Obstacle;
pub use opened::Closed;
pub use remade_merges::remakes_merges;
pub(crate) use remotes::is_no_branch;
pub use remotes::{NotBeside, Remotes};
pub use taken_back::Saved;

/// How many branches one item may have from attempts before this one.
const MOST_ATTEMPTS: u32 = 100;

/// Why something could not be done with a tree.
#[derive(Debug, Error)]
pub enum TreeError {
    /// Git could not be started.
    #[error("git could not be run: {0}")]
    NotRun(#[from] io::Error),
    /// The system does not move the tree.
    #[error("the tree could not be moved: {0}")]
    NotMoved(#[source] io::Error),
    /// A tree that left its place cannot go back there: something else is there, or the system does
    /// not let it.
    #[error("the tree could not be moved back from {}: {error}", files.display())]
    NotPutBack {
        /// Where it is.
        files: PathBuf,
        /// What the system said.
        #[source]
        error: io::Error,
    },
    /// Git refused.
    #[error("git {command} failed: {said}")]
    Refused {
        /// Git's command.
        command: String,
        /// What git said.
        said: String,
    },
    /// Git named a commit by something that is no commit's name.
    #[error(transparent)]
    Commit(#[from] CommitShaError),
    /// A branch cannot have this name.
    #[error(transparent)]
    Branch(#[from] BranchNameError),
    /// A branch asked for cannot be the base.
    #[error(transparent)]
    NotBeside(#[from] NotBeside),
    /// The work does not go onto the base without a person: these files conflict.
    #[error("the work conflicts with the base in {}", .0.join(", "))]
    Conflict(Vec<String>),
    /// Every name for the branch is taken.
    #[error("the branch {0} and every numbered one after it are taken by earlier attempts")]
    NoNameLeft(BranchName),
    /// The worktree no longer matches the state required for this stage.
    #[error("{0}")]
    WorkChanged(&'static str),
    /// Git would take these for new, though they are no work: they stand where files are copied into the
    /// tree, or hold the same as one of those under another name.
    #[error(
        "git does not ignore {}, and no commit takes what stands where run.copy puts its files, or holds \
         what one of them holds. The work is whole on the branch {branch}, without them. Have git ignore \
         them on that branch and go on by hand, or start a new run",
        the_first(files, ", ")
    )]
    NotIgnored {
        /// The files.
        files: Vec<String>,
        /// The branch of the work.
        branch: BranchName,
    },
    /// A commit of the work holds what was copied into the tree.
    #[error(
        "the commit {commit} adds or changes {file}, with content that run.copy keeps out of every \
         commit, so nothing was pushed"
    )]
    Committed {
        /// The file.
        file: String,
        /// The commit.
        commit: CommitSha,
    },
    /// The files of a commit were not brought into the tree, since something there would be lost or is
    /// not moved by git.
    #[error("the files cannot be brought back: {}", the_first(.0, "; "))]
    InTheWay(Vec<Obstacle>),
    /// The files of a commit were brought into the tree, and these are not as the commit has them.
    #[error(
        "once the files had been brought back, these were not as their commit has them: {}",
        the_first(.0, ", ")
    )]
    NotAsCommitted(Vec<String>),
    /// The files of a commit were not all brought into the tree, and those from before were not brought
    /// back there either.
    #[error(
        "{why}. What was there before could not be put back: {error}. The files are in {} as they were \
         left, and the commit {commit} holds the work from before",
        files.display()
    )]
    NotUndone {
        /// The tree.
        files: PathBuf,
        /// The commit with all the work that was in the tree before.
        commit: CommitSha,
        /// Why the files did not come.
        why: Box<TreeError>,
        /// Why those from before did not come back.
        #[source]
        error: Box<TreeError>,
    },
    /// Git said something in a way that is not understood here.
    #[error("git did not say {0} in a way that can be read")]
    Unreadable(&'static str),
    /// A remote command exhausted the run's remaining time.
    #[error("the remote git operation ran out of time")]
    RemoteOutOfTime,
    /// A remote command was cancelled by the run's stop signal.
    #[error("the remote git operation was stopped")]
    RemoteStopped,
}

/// That there are obstacles, without the names in them.
pub(crate) const IN_THE_WAY: &str = "something stands in the way of the files that would come back";

impl TreeError {
    /// A summary that does not repeat command output or private paths. The files that the settings of
    /// the runs name are none.
    pub fn diagnostic(&self) -> Cow<'static, str> {
        let summary = match self {
            Self::NotIgnored { .. } | Self::Committed { .. } => return self.to_string().into(),
            Self::NotRun(_) => "git could not be run",
            Self::NotMoved(_) => "it cannot be moved from its place",
            Self::NotPutBack { .. } => "it cannot be moved back to its place",
            Self::Refused { .. } => "git could not complete its work",
            Self::Commit(_) => "git did not identify a valid commit",
            Self::Branch(_) => "the branch name is invalid",
            Self::NotBeside(NotBeside::OtherRemote { .. }) => {
                "the branch lies on a remote the work does not go to"
            }
            Self::NotBeside(NotBeside::NoBranch(_)) => "there is no branch by that name",
            Self::Conflict(_) => "the work conflicts with the base",
            Self::InTheWay(_) => IN_THE_WAY,
            Self::NotAsCommitted(_) => "the files did not come back as their commit has them",
            Self::NotUndone { .. } => {
                "the files came back in part, and those from before could not be put back"
            }
            Self::NoNameLeft(_) => "the run's branch names are already taken",
            Self::WorkChanged(reason) => reason,
            Self::Unreadable(_) => "git's answer could not be read",
            Self::RemoteOutOfTime => "the remote git operation ran out of time",
            Self::RemoteStopped => "the remote git operation was stopped",
        };
        summary.into()
    }
}

/// The trees of one checkout's runs.
#[derive(Debug, Clone)]
pub struct Trees {
    checkout: PathBuf,
    root: PathBuf,
    budget: Option<(Instant, Arc<AtomicBool>)>,
    /// What the trees get from the checkout and no commit of them takes.
    copied: CopiedPaths,
}

impl Trees {
    /// The trees of the runs of `checkout`, each a directory of `root`, which lies outside it.
    pub fn new(checkout: &Path, root: &Path) -> Self {
        Self {
            checkout: checkout.to_path_buf(),
            root: root.to_path_buf(),
            budget: None,
            copied: CopiedPaths::default(),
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
            return Ok(Workplace { tree, branch, base });
        }
        let place = self.plan(run, self.free(branch, None)?, base)?;
        self.materialize(&place)?;
        Ok(place)
    }

    pub(crate) fn time_left(&self, allowance: Duration) -> Duration {
        self.budget.as_ref().map_or(allowance, |(deadline, _)| {
            allowance.min(deadline.saturating_duration_since(Instant::now()))
        })
    }

    /// Plans a new standalone tree, choosing a name free locally and at the destination.
    /// Save this plan before creating the tree.
    ///
    /// # Errors
    /// The base or destination could not be read, or no branch name was available.
    pub fn reserve(
        &self,
        run: &RunKey,
        wanted: &BranchName,
        base: &str,
    ) -> Result<Workplace, TreeError> {
        self.plan(run, self.free(wanted, Some(base))?, base)
    }

    fn plan(&self, run: &RunKey, branch: BranchName, base: &str) -> Result<Workplace, TreeError> {
        self.refresh(base)?;
        let from = git(
            &self.checkout,
            ["rev-parse", "--verify", &format!("{base}^{{commit}}")],
        )?;
        Ok(Workplace {
            tree: self.root.join(run.as_str()),
            branch,
            base: CommitSha::parse(&from)?,
        })
    }

    /// Creates a planned standalone tree, or verifies a prior creation after interruption.
    ///
    /// # Errors
    /// Git refused creation or the registered branch, worktree or commit differs.
    pub fn materialize(&self, place: &Workplace) -> Result<(), TreeError> {
        if place.tree.parent() != Some(self.root.as_path()) {
            return Err(TreeError::WorkChanged(
                "the planned tree is outside the run directory",
            ));
        }
        if !place.tree.try_exists()? {
            git(
                &self.checkout,
                [
                    OsStr::new("worktree"),
                    OsStr::new("add"),
                    OsStr::new("--quiet"),
                    OsStr::new("--no-track"),
                    OsStr::new("-b"),
                    OsStr::new(place.branch.as_str()),
                    place.tree.as_os_str(),
                    OsStr::new(place.base.as_str()),
                ],
            )?;
        }
        self.registered(&place.tree)?;
        self.require_at(place, &place.base)
    }

    /// Starts a branch from the refreshed base in a prepared linked worktree of this checkout.
    /// The caller confirms the pool lease before calling this method.
    ///
    /// # Errors
    /// The worktree does not belong to this checkout, has changes, or git refuses the new branch.
    pub fn use_prepared(
        &self,
        tree: &Path,
        branch: &BranchName,
        base: &str,
    ) -> Result<Workplace, TreeError> {
        self.registered(tree)?;
        self.refresh(base)?;
        if !self.clean(tree)? {
            return Err(TreeError::WorkChanged(
                "the prepared pool tree has uncommitted changes",
            ));
        }
        let branch = self.free(branch, Some(base))?;
        let base = CommitSha::parse(&git(
            tree,
            ["rev-parse", "--verify", &format!("{base}^{{commit}}")],
        )?)?;
        git(
            tree,
            [
                "switch",
                "--quiet",
                "--no-track",
                "--create",
                branch.as_str(),
                base.as_str(),
            ],
        )?;
        Ok(Workplace {
            tree: tree.to_path_buf(),
            branch,
            base,
        })
    }

    fn registered(&self, tree: &Path) -> Result<(), TreeError> {
        let linked = git(tree, ["rev-parse", "--path-format=absolute", "--git-dir"])?;
        let common = git(
            tree,
            ["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let expected = git(
            &self.checkout,
            ["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let directory = tree.canonicalize()?;
        let registered = git(&self.checkout, ["worktree", "list", "--porcelain", "-z"])?;
        if linked == common
            || common != expected
            || !registered
                .split('\0')
                .filter_map(|line| line.strip_prefix("worktree "))
                .filter_map(|path| Path::new(path).canonicalize().ok())
                .any(|path| path == directory)
        {
            return Err(TreeError::WorkChanged(
                "the tree is no longer a registered linked worktree",
            ));
        }
        Ok(())
    }

    /// Fetches `base` when it is a remote's branch.
    fn refresh(&self, base: &str) -> Result<(), TreeError> {
        if let (Some(remote), branch) = self.split(base)? {
            self.git_remote(
                &self.checkout,
                "fetch",
                ["fetch", "--quiet", &remote, branch],
            )?;
        }
        Ok(())
    }

    /// Brings what `wanted` names at `destination` into `dir`'s repository, and changes no ref.
    fn fetch(&self, dir: &Path, destination: &str, wanted: &str) -> Result<(), TreeError> {
        self.git_remote(
            dir,
            "fetch",
            [
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-write-fetch-head",
                "--",
                destination,
                wanted,
            ],
        )
        .map(drop)
    }

    fn git_remote<A: AsRef<OsStr>>(
        &self,
        dir: &Path,
        operation: &'static str,
        arguments: impl IntoIterator<Item = A>,
    ) -> Result<String, TreeError> {
        let mut command = git_command(dir);
        command.args(arguments);
        let output = self.within_budget(command, operation)?;
        if !output.status.success() {
            return Err(TreeError::Refused {
                command: operation.to_owned(),
                said: "the remote operation did not succeed".to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned())
    }

    /// Runs `command`, which can wait for the remote, until the run's time is up or it is stopped.
    fn within_budget(
        &self,
        command: Command,
        operation: &'static str,
    ) -> Result<Output, TreeError> {
        let (deadline, stop) = self.budget.as_ref().map_or_else(
            || (Instant::now() + Duration::from_secs(120), &NEVER),
            |(deadline, stop)| (*deadline, stop.as_ref()),
        );
        capture(command, None, deadline, stop).map_err(|failure| match failure.error {
            CaptureError::Io(error) => TreeError::NotRun(error),
            CaptureError::OutOfTime => TreeError::RemoteOutOfTime,
            CaptureError::Stopped => TreeError::RemoteStopped,
            CaptureError::TooLarge => TreeError::Refused {
                command: operation.to_owned(),
                said: "the remote operation exceeded its output limit".to_owned(),
            },
        })
    }

    /// Puts the work of `tree` on top of `base` as it is now. Answers the commit it went onto when
    /// that moved the work, and none when the work was on top of it already. On a conflict the tree
    /// is left as it was before.
    ///
    /// # Errors
    /// [`TreeError::Conflict`] naming the files, or [`TreeError`] when git cannot do it.
    pub(crate) fn rebase(
        &self,
        place: &Workplace,
        head: &CommitSha,
        base: &str,
    ) -> Result<Option<CommitSha>, TreeError> {
        self.refresh(base)?;
        let onto = CommitSha::parse(&git(
            &place.tree,
            ["rev-parse", "--verify", &format!("{base}^{{commit}}")],
        )?)?;
        self.rebase_onto(place, head, onto, &[])
    }

    /// Puts the work on top of `base` as the remote has it now, for a push to the `target`. A commit
    /// made for that refers to `issues`.
    ///
    /// # Errors
    /// [`TreeError::Conflict`] naming the files, or [`TreeError`] when git cannot do it.
    pub(crate) fn rebase_for_push(
        &self,
        place: &Workplace,
        head: &CommitSha,
        base: &str,
        target: Option<&PublicationTarget>,
        issues: &[u64],
    ) -> Result<Option<CommitSha>, TreeError> {
        let branch = BranchName::parse(self.forge_branch(base)?)?;
        let destination = match target {
            Some(target) => self.checked_destination(base, target)?,
            None => self.push_destination(base)?,
        };
        let onto = self
            .remote_ref(&destination, &branch)?
            .ok_or(TreeError::WorkChanged(
                "the remote base branch is unavailable",
            ))?;
        if onto != place.base
            && !run(
                &place.tree,
                ["cat-file", "-e", &format!("{onto}^{{commit}}")],
            )?
            .status
            .success()
        {
            if let Some(target) = target {
                Self::require_read_destination(&place.tree, &destination, target)?;
            }
            self.fetch(&place.tree, &destination, onto.as_str())?;
        }
        self.rebase_onto(place, head, onto, issues)
    }

    fn rebase_onto(
        &self,
        place: &Workplace,
        head: &CommitSha,
        onto: CommitSha,
        issues: &[u64],
    ) -> Result<Option<CommitSha>, TreeError> {
        self.require_at(place, head)?;
        let tree = &place.tree;
        if onto == place.base {
            return Ok(None);
        }
        if git(tree, ["merge-base", place.base.as_str(), onto.as_str()])? != place.base.as_str() {
            return Err(TreeError::WorkChanged(
                "the remote base no longer descends from the recorded base",
            ));
        }
        if git(tree, ["merge-base", head.as_str(), onto.as_str()])? == onto.as_str() {
            return Ok(Some(onto));
        }
        // A rebase leaves a merge out, and what was settled in it with it.
        if !git(
            tree,
            [
                "rev-list",
                "--merges",
                "--max-count=1",
                &format!("{onto}..{head}"),
            ],
        )?
        .is_empty()
        {
            let conflicts = self.bring_in(place, &Bringing::of_base(onto.clone()), issues)?;
            if conflicts.is_empty() {
                return Ok(Some(onto));
            }
            self.undo_merge(place)?;
            let files = conflicts.into_iter().map(|conflict| conflict.file);
            return Err(TreeError::Conflict(files.collect()));
        }
        let rebased = run(tree, ["rebase", "--quiet", onto.as_str()])?;
        if !rebased.status.success() {
            let files = git(tree, ["diff", "--name-only", "--diff-filter=U"])?;
            git(tree, ["rebase", "--abort"])?;
            return Err(TreeError::Conflict(
                files.lines().map(str::to_owned).collect(),
            ));
        }
        Ok(Some(onto))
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
        let look = ["cat-file", "-e", &format!("{commit}^{{commit}}")];
        Ok(run(&place.tree, look)?.status.success())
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

/// What git prints for `arguments` in `dir`, without the line's end.
fn git<A: AsRef<OsStr>>(
    dir: &Path,
    arguments: impl IntoIterator<Item = A>,
) -> Result<String, TreeError> {
    let arguments: Vec<A> = arguments.into_iter().collect();
    let output = run(dir, &arguments)?;
    let command = arguments
        .iter()
        .map(|argument| argument.as_ref().to_string_lossy())
        .find(|argument| !argument.starts_with('-') && !argument.contains('='))
        .unwrap_or_default();
    let said = answered(&command, output)?;
    Ok(String::from_utf8_lossy(&said).trim_end().to_owned())
}

/// What git printed for its `command`.
fn answered(command: &str, output: Output) -> Result<Vec<u8>, TreeError> {
    if output.status.success() {
        return Ok(output.stdout);
    }
    Err(TreeError::Refused {
        command: command.to_owned(),
        said: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

/// Runs git in `dir`, asking nobody anything.
fn run<A: AsRef<OsStr>>(dir: &Path, arguments: impl IntoIterator<Item = A>) -> io::Result<Output> {
    git_command(dir)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
}

/// Whether the repository of `dir` has the `setting` on.
fn is_set(dir: &Path, setting: &str) -> io::Result<bool> {
    let set = run(dir, ["config", "--type=bool", "--get", setting])?;
    Ok(set.stdout.starts_with(b"true"))
}

/// Git in `dir`, which asks nobody anything. It starts no upkeep of its own behind a fetch, a commit
/// or a rebase: that would clear away the record of a worktree that is still being added. No hook
/// runs unless the command names where its hooks are: a repository may keep them among the files of
/// the tree, where an agent writes, and git runs one for as little as a look at the tree.
pub(crate) fn git_command(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .arg("-C")
        .arg(dir)
        .env("GIT_TERMINAL_PROMPT", "0");
    command
}
