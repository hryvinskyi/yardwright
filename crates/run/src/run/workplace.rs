//! Where a run's work is, and what comes into its branch from beside it.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;

/// Where a run's work is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workplace {
    /// The directory of its tree.
    pub tree: PathBuf,
    /// The branch the work is on.
    pub branch: BranchName,
    /// The newest commit of the base that the branch holds: what the branch changes is counted from it.
    pub base: CommitSha,
    /// The commit the work goes on from when that is not the base: the one it began from, or a later one of
    /// others. Neither it nor any before it is ever written anew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<StartCommit>,
}

/// The commit that work starts from when that is not its base, by who has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartCommit {
    /// A pull request shows it, so others have it and all that is below it.
    Shown(CommitSha),
    /// It is the end of a branch of this machine, and nobody else may ever have seen it.
    OnlyHere {
        /// The commit.
        commit: CommitSha,
        /// The commit below it that a pull request showed, where the work on that branch began from one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shown: Option<Box<CommitSha>>,
    },
}

impl StartCommit {
    /// The commit itself.
    pub const fn commit(&self) -> &CommitSha {
        match self {
            Self::Shown(commit) | Self::OnlyHere { commit, .. } => commit,
        }
    }

    /// The newest commit of it that others have, with all that is below that one; none when nothing says
    /// that they have any but the base.
    pub fn shown(&self) -> Option<&CommitSha> {
        match self {
            Self::Shown(commit) => Some(commit),
            Self::OnlyHere { shown, .. } => shown.as_deref(),
        }
    }
}

impl Workplace {
    /// The commit the work starts from, at which its tree is made.
    pub fn start(&self) -> &CommitSha {
        self.from.as_ref().map_or(&self.base, StartCommit::commit)
    }
}

/// Work that comes into a run's branch from beside it, such as what its base got meanwhile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bringing {
    /// The commit that comes in.
    pub commit: CommitSha,
    /// The commit of the base the work goes from once that is in.
    pub base: CommitSha,
    /// The files git could not bring together, which the agent has to settle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<Conflict>,
    /// What comes in once this is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Box<Bringing>>,
}

impl Bringing {
    /// What the base got until `commit`.
    pub fn of_base(commit: CommitSha) -> Self {
        Self {
            base: commit.clone(),
            commit,
            conflicts: Vec::new(),
            then: None,
        }
    }

    /// Whether it is the base that comes in, and not what the pull request holds beside the work.
    pub fn is_of_base(&self) -> bool {
        self.commit == self.base
    }

    /// Whether the base comes in, with it or once it is in.
    pub fn leads_to_the_base(&self) -> bool {
        self.is_of_base() || self.then.as_deref().is_some_and(Self::leads_to_the_base)
    }

    /// The first line of the commit that brings it into `branch`.
    pub fn subject(&self, branch: &BranchName) -> String {
        let brought = if self.is_of_base() {
            "the base"
        } else {
            "what the pull request holds"
        };
        format!("Merge {brought} into {branch}")
    }
}

/// A file git could not bring together with what comes into the branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    /// Its path in the repository.
    pub file: String,
    /// What the merge left there, where git put no marks into the file: one side removed or replaced
    /// it. A file nobody has touched since is known by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_as: Option<String>,
}
