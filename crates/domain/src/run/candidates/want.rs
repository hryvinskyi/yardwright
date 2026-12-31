//! What is asked of a checkout about its candidates.

use serde::{Deserialize, Serialize};

use super::lists::Picked;
use super::{CandidateAnswer, CandidateRefusal};
use crate::ids::ProposalId;
use crate::item::SendingKey;
use crate::proposal::{CandidateDigest, ProposedName};
use crate::radar::BranchName;

/// What is asked. A key names one thing that is asked for: asked again under the same key, it is not begun a
/// second time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum CandidateWant {
    /// To be told what is there: the scenarios, the candidates that are kept, and what is at work.
    Look {
        /// A candidate that is to be told of as well when it is not among the newest.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        candidate: Option<CandidateDigest>,
    },
    /// To be told what came of checking a candidate.
    Report {
        /// The candidate.
        candidate: CandidateDigest,
    },
    /// To join changes and check them.
    Check {
        /// What names this check.
        key: SendingKey,
        /// The scenario they are joined and checked by.
        scenario: ProposedName,
        /// The changes.
        changes: ChosenChanges,
    },
    /// To check a candidate once more.
    Again {
        /// What names this check.
        key: SendingKey,
        /// The candidate.
        candidate: CandidateDigest,
        /// How much of it is tried.
        how: Retry,
    },
    /// To end a check. What it tried is kept.
    Stop {
        /// The key under which the check was asked for.
        key: SendingKey,
    },
    /// To put a candidate before those who may approve it.
    Propose {
        /// What names this.
        key: SendingKey,
        /// The candidate.
        candidate: CandidateDigest,
    },
    /// To publish an approved candidate.
    Publish {
        /// What names this.
        key: SendingKey,
        /// The candidate.
        candidate: CandidateDigest,
        /// The proposal that the person was shown.
        proposal: ProposalId,
    },
    /// To write on their work items what the changes do that break a check.
    Tell {
        /// What names this.
        key: SendingKey,
        /// The candidate.
        candidate: CandidateDigest,
    },
    /// To delete all that is kept of a candidate.
    Remove {
        /// What names this.
        key: SendingKey,
        /// The candidate.
        candidate: CandidateDigest,
    },
}

/// The changes to join.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChosenChanges {
    /// Those that the project's command lists.
    Listed,
    /// These branches.
    Branches(Picked<BranchName>),
}

/// Changes of a candidate, each by its place in the order in which they are joined, from 0.
pub type ChangePlaces = Picked<u16>;

/// How much of a candidate is tried once more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retry {
    /// What was not tried yet.
    GoOn,
    /// Everything.
    AllOver,
    /// Another candidate, of the same changes without these.
    Without(ChangePlaces),
}

impl CandidateWant {
    /// Whether `answer` is one to this.
    pub fn is_answered_by(&self, answer: &CandidateAnswer) -> bool {
        match answer {
            CandidateAnswer::Here(_) => matches!(self, Self::Look { .. }),
            CandidateAnswer::Report(_) => matches!(self, Self::Report { .. }),
            CandidateAnswer::Began => self.begins_something(),
            CandidateAnswer::Stops | CandidateAnswer::Over => matches!(self, Self::Stop { .. }),
            CandidateAnswer::Refused(why) => self.is_refused_for(why),
        }
    }

    fn is_refused_for(&self, why: &CandidateRefusal) -> bool {
        match why {
            CandidateRefusal::NoRecord => match self {
                Self::Report { .. }
                | Self::Again { .. }
                | Self::Propose { .. }
                | Self::Publish { .. }
                | Self::Tell { .. }
                | Self::Remove { .. } => true,
                Self::Look { .. } | Self::Check { .. } | Self::Stop { .. } => false,
            },
            CandidateRefusal::NoScenario => matches!(
                self,
                Self::Check { .. } | Self::Again { .. } | Self::Publish { .. }
            ),
            CandidateRefusal::NotAmongThem => matches!(self, Self::Again { .. }),
            CandidateRefusal::NotFromBrowser => matches!(self, Self::Publish { .. }),
            CandidateRefusal::Runs
            | CandidateRefusal::TooLate
            | CandidateRefusal::NotStarted(_) => self.begins_something(),
            CandidateRefusal::Unreadable(_) => !matches!(self, Self::Stop { .. }),
        }
    }

    /// Whether a process of its own does it.
    const fn begins_something(&self) -> bool {
        match self {
            Self::Check { .. }
            | Self::Again { .. }
            | Self::Propose { .. }
            | Self::Publish { .. }
            | Self::Tell { .. }
            | Self::Remove { .. } => true,
            Self::Look { .. } | Self::Report { .. } | Self::Stop { .. } => false,
        }
    }
}
