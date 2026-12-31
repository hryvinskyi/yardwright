//! What is written down of a run's wait for the checks of the forge.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use yw_domain::commit::CommitSha;

/// The wait for the forge's checks on one published commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiRecord {
    /// The commit the run published.
    pub head: CommitSha,
    /// The commit the forge made of the published one and the base, which the checks judge since.
    #[serde(default)]
    pub with_base: Option<CommitSha>,
    /// Whether the forge was asked for that merge. It can make it at any time from then on.
    #[serde(default)]
    pub base_asked: bool,
    /// How the last wait ended; none while one goes on.
    pub outcome: Option<CiOutcome>,
    /// How many times refused or cancelled jobs were started again on this commit.
    pub reruns: u32,
    /// The jobs that were, so their old answer no longer counts.
    pub restarted: BTreeSet<u64>,
    /// Whether the repository's comment for this commit is on the pull request.
    pub commented: bool,
}

impl CiRecord {
    pub fn of(head: CommitSha) -> Self {
        Self {
            head,
            with_base: None,
            base_asked: false,
            outcome: None,
            reruns: 0,
            restarted: BTreeSet::new(),
            commented: false,
        }
    }

    /// Follows the checks of `head`, which holds the published commit and the base, from here on.
    pub fn go_on_with(&mut self, head: CommitSha) {
        *self = Self {
            with_base: Some(head),
            ..Self::of(self.head.clone())
        };
    }
}

/// How a wait for the forge's checks ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiOutcome {
    /// Every check accepted the commit.
    Accepted,
    /// One refused it.
    Refused,
    /// One ended without judging it.
    Interrupted,
    /// They did not all answer in time.
    TimedOut,
    /// The branch is at a commit the run did not publish.
    OtherCommit,
}
