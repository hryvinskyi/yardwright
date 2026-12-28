//! The tree a run works in: a git worktree of the checkout, on a branch of its own.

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
use yw_domain::run::setup::BranchPrefix;
use yw_run::{Bringing, PublicationTarget, RunKey, Workplace};

use crate::supervise::{CaptureError, NEVER, capture};

mod brought_back;
mod brought_in;
mod opened;
mod published;
mod remotes;

pub use brought_back::{Standing, branch_at};
pub use opened::Closed;
pub(crate) use remotes::is_no_branch;
pub use remotes::{NotBeside, Remotes};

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

impl TreeError {
    /// A summary that does not repeat command output or private paths.
    pub const fn diagnostic(&self) -> &'static str {
        match self {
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
            Self::NoNameLeft(_) => "the run's branch names are already taken",
            Self::WorkChanged(reason) => reason,
            Self::Unreadable(_) => "git's answer could not be read",
            Self::RemoteOutOfTime => "the remote git operation ran out of time",
            Self::RemoteStopped => "the remote git operation was stopped",
        }
    }
}

/// The trees of one checkout's runs.
#[derive(Debug, Clone)]
pub struct Trees {
    checkout: PathBuf,
    root: PathBuf,
    budget: Option<(Instant, Arc<AtomicBool>)>,
}

impl Trees {
    /// The trees of the runs of `checkout`, each a directory of `root`, which lies outside it.
    pub fn new(checkout: &Path, root: &Path) -> Self {
        Self {
            checkout: checkout.to_path_buf(),
            root: root.to_path_buf(),
            budget: None,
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

    /// The remote `base` is a branch of, if it is one, and the branch's name there.
    fn split<'b>(&self, base: &'b str) -> Result<(Option<String>, &'b str), TreeError> {
        if !base.contains('/') {
            return Ok((None, base));
        }
        let (remote, branch) = self.remotes()?.split(base);
        Ok((remote, branch))
    }

    /// The remotes of the checkout.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list them.
    pub fn remotes(&self) -> Result<Remotes, TreeError> {
        let listed = git(&self.checkout, ["remote"])?;
        Ok(Remotes::new(listed.lines().map(str::to_owned)))
    }

    /// The branch `branch` where `base` is one: of the same remote, or of the checkout itself.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes, when work against that branch would go to another
    /// remote than work against `base`, and when the checkout is to have the branch and does not.
    pub fn beside(&self, base: &str, branch: &BranchName) -> Result<String, TreeError> {
        let remotes = self.remotes()?;
        let named = remotes.beside(base, branch)?;
        // A remote can have got the branch since it was last asked.
        if remotes.split(&named).0.is_some() || self.has_branch(branch)? {
            return Ok(named);
        }
        Err(NotBeside::NoBranch(branch.clone()).into())
    }

    /// Whether Git takes `name` for a branch of the checkout. By a name alone it finds tags, branches of
    /// remotes and marks of its own as well.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn has_branch(&self, name: &BranchName) -> Result<bool, TreeError> {
        let branch = format!("refs/heads/{name}");
        let kept = run(&self.checkout, ["show-ref", "--verify", "--quiet", &branch])?;
        let asked = ["rev-parse", "--verify", "--quiet", "--symbolic-full-name"];
        let found = run(&self.checkout, asked.into_iter().chain([name.as_str()]))?;
        // A branch can stand for another one, whose name Git then answers.
        let is_found = String::from_utf8_lossy(&found.stdout).starts_with("refs/heads/");
        Ok(kept.status.success() && is_found)
    }

    /// The remote a branch published against `base` is pushed to: the one `base` is a branch of,
    /// else `origin`.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes.
    pub fn remote_of(&self, base: &str) -> Result<String, TreeError> {
        Ok(remotes::published_to(self.split(base)?.0))
    }

    /// The branch that keeps Git from making any that begins with `prefix`: one of the checkout, or one
    /// of the remote that work against `base` goes to, as that was last fetched.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes or the branches.
    pub fn in_the_way_of(
        &self,
        prefix: &BranchPrefix,
        base: &str,
    ) -> Result<Option<BranchName>, TreeError> {
        let kept = [
            "refs/heads/".to_owned(),
            format!("refs/remotes/{}/", self.remote_of(base)?),
        ];
        let stems = || {
            kept.iter()
                .flat_map(|kept| prefix.stems().map(move |stem| (kept, stem)))
        };
        let list = ["for-each-ref".to_owned(), "--format=%(refname)".to_owned()];
        let list = list
            .into_iter()
            .chain(stems().map(|(kept, stem)| format!("{kept}{stem}")));
        // Git lists what lies under each name as well, and that is in nobody's way.
        let listed = git(&self.checkout, list)?;
        let listed: Vec<&str> = listed.lines().collect();
        let taken = stems().find(|(kept, stem)| listed.contains(&format!("{kept}{stem}").as_str()));
        Ok(taken.map(|(_, stem)| BranchName::parse(stem)).transpose()?)
    }

    /// Whether the commit `at` does nothing but join `own` and `brought`, in this order: it holds just
    /// what Git makes of the two in a run's tree. One whose conflicts an agent settled holds its work.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn joins(
        &self,
        at: &CommitSha,
        own: &CommitSha,
        brought: &CommitSha,
    ) -> Result<bool, TreeError> {
        let commit = ["rev-list", "--parents", "--max-count=1", at.as_str()];
        if git(&self.checkout, commit)? != format!("{at} {own} {brought}") {
            return Ok(false);
        }
        let merged = merge_tree(git_command(&self.checkout), own, brought)
            .env("GIT_ATTR_SOURCE", own.as_str())
            .output()?;
        self.holds(at, &merged)
    }

    /// Whether `merge`, at the publication's branch, holds just what Git itself makes of the
    /// published commit and `brought`. One whose conflict a person settled, or that anything was
    /// added to, does not.
    ///
    /// # Errors
    /// The commits could not be fetched from the publication's destination, or Git could not merge
    /// them.
    pub fn is_plain_merge(
        &self,
        base: &str,
        target: &PublicationTarget,
        merge: &CommitSha,
        brought: &CommitSha,
    ) -> Result<bool, TreeError> {
        let destination = self.checked_destination(base, target)?;
        let branch = format!("refs/heads/{}", target.branch);
        self.fetch(&self.checkout, &destination, &branch)?;
        let merged = self.within_budget(
            merging_as_the_forge_does(&self.checkout, &target.head, brought),
            "merge-tree",
        )?;
        self.holds(merge, &merged)
    }

    /// Whether `merge` holds just what Git `merged` when it made that merge again.
    fn holds(&self, merge: &CommitSha, merged: &Output) -> Result<bool, TreeError> {
        match merged.status.code() {
            Some(0) => {
                let tree = format!("{merge}^{{tree}}");
                let held = git(&self.checkout, ["rev-parse", "--verify", "--quiet", &tree])?;
                Ok(String::from_utf8_lossy(&merged.stdout).trim() == held.trim())
            }
            // The two conflict, so whatever settled that is a person's.
            Some(1) => Ok(false),
            _ => Err(TreeError::Refused {
                command: "merge-tree".to_owned(),
                said: "the merge could not be made again".to_owned(),
            }),
        }
    }

    /// The name of the branch `base` is on the forge.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes.
    pub fn forge_branch<'b>(&self, base: &'b str) -> Result<&'b str, TreeError> {
        Ok(self.split(base)?.1)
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

    /// Commits everything in `tree` that is not committed yet, and answers the commit its branch is
    /// at then. The repository's own hooks do not run: they can be files of the tree, which an
    /// agent may have written, and the project's checks judge the work.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot commit.
    pub fn commit(&self, tree: &Path, message: &str) -> Result<CommitSha, TreeError> {
        git(tree, ["add", "--all"])?;
        if !git(tree, ["status", "--porcelain"])?.is_empty() {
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

    pub(crate) fn head(&self, place: &Workplace) -> Result<CommitSha, TreeError> {
        self.require_branch(place)?;
        Ok(CommitSha::parse(&git(&place.tree, ["rev-parse", "HEAD"])?)?)
    }

    pub(crate) fn clean_head(&self, place: &Workplace) -> Result<CommitSha, TreeError> {
        self.require_branch(place)?;
        if !self.clean(&place.tree)? {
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
        if self.clean_head(place)? != *head {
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
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned());
    }
    let command = arguments
        .iter()
        .map(|argument| argument.as_ref().to_string_lossy())
        .find(|argument| !argument.starts_with('-') && !argument.contains('='))
        .map(std::borrow::Cow::into_owned)
        .unwrap_or_default();
    Err(TreeError::Refused {
        command,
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

/// The merge of the two commits as a tree, made without this machine's own ways to merge: the forge
/// knows neither its merge drivers and attributes nor its settings for renames.
fn merging_as_the_forge_does(dir: &Path, own: &CommitSha, brought: &CommitSha) -> Command {
    let no_attributes = if own.as_str().len() == 64 {
        "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321"
    } else {
        "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
    };
    let mut command = git_command(dir);
    command
        .env("GIT_ATTR_SOURCE", no_attributes)
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args(["-c", "core.attributesFile=/dev/null"])
        .args(["-c", "merge.renames=true"])
        .args(["-c", "merge.renameLimit=7000"])
        .args(["-c", "merge.directoryRenames=conflict"])
        .args(["-c", "merge.renormalize=false"]);
    merge_tree(command, own, brought)
}

/// `git`, set up as the caller needs it, asked for the merge of the two commits as a tree.
fn merge_tree(mut git: Command, own: &CommitSha, brought: &CommitSha) -> Command {
    git.args(["merge-tree", "--write-tree", "--no-messages"])
        .args([own.as_str(), brought.as_str()])
        .stdin(Stdio::null());
    git
}

/// Whether the Git of this machine merges two commits without a work tree and without the attributes
/// of the checkout, as [`Trees::is_plain_merge`] has it do: Git 2.41 and newer.
///
/// # Errors
/// Git could not be started.
pub fn remakes_merges() -> io::Result<bool> {
    let said = Command::new("git").arg("--version").output()?.stdout;
    let said = String::from_utf8_lossy(&said);
    let mut numbers = said
        .split_whitespace()
        .nth(2)
        .unwrap_or_default()
        .split('.')
        .map_while(|number| number.parse::<u32>().ok());
    Ok((numbers.next(), numbers.next()) >= (Some(2), Some(41)))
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
