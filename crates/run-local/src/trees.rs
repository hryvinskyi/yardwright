//! The tree a run works in: a git worktree of the checkout, on a branch of its own.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use thiserror::Error;

use yw_domain::commit::{CommitSha, CommitShaError};
use yw_domain::radar::{BranchName, BranchNameError};
use yw_domain::run::copied::CopiedPath;
use yw_run::{Bringing, PublicationTarget, Workplace};

mod brought_back;
mod brought_in;
mod came_in;
mod cleared;
mod compared;
mod conflicting;
mod copied;
#[cfg(test)]
mod copied_tests;
mod elsewhere;
mod found_before;
mod git;
mod gone_back;
mod kept_out;
mod known_to_git;
mod let_go;
mod names;
mod obstacles;
mod opened;
mod placed;
mod published;
mod remade_merges;
#[cfg(test)]
mod remade_merges_tests;
mod remotes;
#[cfg(test)]
mod remotes_tests;
mod started;
mod taken_along;
mod taken_back;

pub use brought_back::{Standing, branch_at};
pub use came_in::Known;
pub use conflicting::Conflicts;
use copied::the_first;
pub use copied::{CopyError, NotCopied, Unfit};
pub(crate) use git::git_command;
use git::{git, has_commit, run};
pub use gone_back::GoneBack;
pub use let_go::{LetGo, OnlyHere};
pub use names::named_files;
pub use obstacles::Obstacle;
pub use opened::Closed;
pub use remade_merges::remakes_merges;
pub use remotes::{Bases, BranchPlace, NotBeside, Remotes};
pub use started::{StartBranch, TreeStart};
pub use taken_along::Leaves;
pub use taken_back::Saved;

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
    /// A branch cannot have the name a person chose for it: one is there by that name, by the same in
    /// other letters, or on the way to it or from it.
    #[error("there can be no branch {wanted} beside the branch {by}, which is there {at}")]
    NameTaken {
        /// The name.
        wanted: BranchName,
        /// The branch that keeps it from being made.
        by: BranchName,
        /// Where that one is.
        at: BranchPlace,
    },
    /// The branch to go on in, or to delete, is checked out in another worktree, and git gives it to one
    /// at a time.
    #[error("the branch {branch} is open in {}", tree.display())]
    OpenElsewhere {
        /// The branch.
        branch: BranchName,
        /// That worktree.
        tree: PathBuf,
    },
    /// The branch to go on in holds work on this machine that its pull request does not show.
    #[error(
        "the branch {branch} has commits on this machine that its pull request does not show: {commits}"
    )]
    HasOwnCommits {
        /// The branch.
        branch: BranchName,
        /// How many they are.
        commits: u64,
    },
    /// The remote has another commit than the one that was seen there.
    #[error(
        "it was at {seen} when it was looked at, and {}",
        is.as_ref().map_or_else(|| "is gone now".to_owned(), |is| format!("is at {is} now"))
    )]
    Moved {
        /// The commit that was seen.
        seen: CommitSha,
        /// The one that is there now, if any.
        is: Option<CommitSha>,
    },
    /// The branch no longer holds a commit that others may have it with.
    #[error(
        "the work does not hold the commit {0} any more, which is not the run's to write anew, so \
         nothing was pushed"
    )]
    WouldRewrite(CommitSha),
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

/// That there are these `obstacles`, without the names in them.
pub(crate) fn without_names(obstacles: &[Obstacle]) -> &'static str {
    if matches!(obstacles, [Obstacle::Locked(_)]) {
        "a git that works in the worktree, or one that was killed there, holds its index"
    } else {
        "something stands in the way of the files that would come back"
    }
}

impl TreeError {
    /// A summary that does not repeat command output or private paths. The files that the settings of
    /// the runs name are none.
    pub fn diagnostic(&self) -> Cow<'static, str> {
        let summary = match self {
            Self::NotIgnored { .. }
            | Self::Committed { .. }
            | Self::HasOwnCommits { .. }
            | Self::Moved { .. }
            | Self::WouldRewrite(_) => return self.to_string().into(),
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
            Self::InTheWay(obstacles) => without_names(obstacles),
            Self::NotAsCommitted(_) => "the files did not come back as their commit has them",
            Self::NotUndone { .. } => {
                "the files came back in part, and those from before could not be put back"
            }
            Self::NameTaken { at, .. } => match at {
                BranchPlace::Here => {
                    "a branch of this machine keeps the chosen name from being made"
                }
                BranchPlace::Remote(_) => {
                    "a branch at the remote keeps the chosen name from being made"
                }
            },
            Self::OpenElsewhere { .. } => "the branch is open in another worktree on this machine",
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

    /// Puts the work of `tree` on top of `base` as it is now, or brings that into work which holds a
    /// merge or began from commits of others. Answers the commit it went onto when that moved the work,
    /// and none when the work was on top of it already. On a conflict the tree is left as it was before.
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

    /// Does the same with `base` as the remote has it now, for a push to the `target`. A commit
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
        if onto != place.base && !has_commit(&place.tree, &onto)? {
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
        // A rebase writes the commits of others anew with those of the run, and leaves a merge out, and
        // what was settled in it with it.
        let its_own = format!("{onto}..{head}");
        let merges = ["rev-list", "--merges", "--max-count=1", &its_own];
        if place.from.is_some() || !git(tree, merges)?.is_empty() {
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
