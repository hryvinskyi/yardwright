//! What of the open pull request of a run is left to its person: how it went apart from what the run knows of it,
//! as its machine last saw it.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::commit::{CommitSha, read_full_if_any};
use crate::radar::BranchName;

/// How the open pull request of a run differs from what the run knows of it, in one way at least.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ToldDrift", into = "ToldDrift")]
pub struct PullDrift(ToldDrift);

/// The differences as a machine writes them down, which may be none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldDrift {
    /// The branch the pull request goes into on the forge, when that is not the one the run keeps to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<BranchName>,
    /// The commit its branch shows, by its full name, when others pushed to it or the run cannot go back
    /// below it.
    #[serde(
        default,
        deserialize_with = "read_full_if_any",
        skip_serializing_if = "Option::is_none"
    )]
    pub head: Option<CommitSha>,
    /// Whether the run keeps work on its machine that the pull request does not show.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unpublished: bool,
    /// Whether the run is still to go back to an earlier turn, which it does before anything else there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub goes_back: bool,
    /// Whether the run, which cannot bring the files back below `head`, can go back there without them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub without_files: bool,
}

/// A text that names no difference where there is to be one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a pull request went apart from its run in one way at least")]
pub struct NoDrift;

impl ToldDrift {
    /// The differences; `None` when there is none.
    pub fn drift(self) -> Option<PullDrift> {
        (self != Self::default()).then_some(PullDrift(self))
    }
}

impl TryFrom<ToldDrift> for PullDrift {
    type Error = NoDrift;

    fn try_from(told: ToldDrift) -> Result<Self, Self::Error> {
        told.drift().ok_or(NoDrift)
    }
}

impl From<PullDrift> for ToldDrift {
    fn from(drift: PullDrift) -> Self {
        drift.0
    }
}
