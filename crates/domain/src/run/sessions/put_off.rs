//! Words said to a run that its machine leaves waiting, and why.

use serde::{Deserialize, Serialize};

use crate::item::SendingKey;

/// Words said to a run that its machine saw and did not take. They go on waiting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutOff {
    /// The key of their sending.
    pub key: SendingKey,
    /// Why it did not take them.
    pub why: WhyPutOff,
}

/// Why a machine does not take words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyPutOff {
    /// It names no profile that the words choose.
    NoAgents,
    /// It names the profile, and the agent's program cannot work there.
    NotReady,
    /// The run has as many sessions as it can have.
    TooManySessions,
    /// A review or a return is asked for, and the run has work beside what its pull request shows, which the
    /// run has to bring together first.
    BranchesApart,
    /// The files are to go back, and one that git does not keep lies where one of them goes.
    FileInTheWay,
    /// The files are to go back, and a submodule was at another commit there: git does not move its files.
    SubmoduleMoved,
    /// The run is to go back, and a git that is at work in its tree, or one that was killed there, holds the
    /// index: nothing in the tree can be saved by a commit.
    TreeLocked,
    /// The files are to go back, and the commit that held them is no longer there.
    CommitGone,
    /// The files are to go back, and work of others came into the branch since, which would be undone.
    OthersCameIn,
    /// A reason not known here, which a newer yw may tell.
    #[serde(other)]
    Other,
}
