//! Why something could not be done with a tree, and what of that may be told outside this machine.

use std::borrow::Cow;
use std::io;
use std::path::PathBuf;

use thiserror::Error;

use yw_domain::commit::{CommitSha, CommitShaError};
use yw_domain::radar::{BranchName, BranchNameError};

use super::copied::the_first;
use super::{BranchPlace, NotBeside, Obstacle};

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
    /// The files of a tree that nobody needs cannot all be deleted.
    #[error("{} could not be deleted: {error}", tree.display())]
    NotDeleted {
        /// Where they are.
        tree: PathBuf,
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
    /// Git compares the files of another folder with the commit.
    #[error(
        "git is told to look for the files of this work in another folder; git config --show-origin \
         core.worktree says where that is set: take it out there, and take back with git checkout what git \
         status names then"
    )]
    Elsewhere,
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
            Self::NotDeleted { .. } => "its files cannot all be deleted",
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
            Self::Elsewhere => "git is told to look for the files of the work in another folder",
            Self::Unreadable(_) => "git's answer could not be read",
            Self::RemoteOutOfTime => "the remote git operation ran out of time",
            Self::RemoteStopped => "the remote git operation was stopped",
        };
        summary.into()
    }
}
