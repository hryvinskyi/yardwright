//! What a member asks of the machine of a run of theirs while they look at the run, and what the machine
//! answers. An ask is about now: it waits a moment and no longer, and doing twice what it asks does no
//! more than doing it once.

use serde::{Deserialize, Serialize};

use super::RunKey;
use super::conflicts::BaseConflicts;
use super::deletion::WorkDeletion;
use super::output::{OutputPart, RunOutputs, WantedOutput};
use super::tree::RunTrees;
use super::tree_files::{SoughtName, TreeFiles};
use crate::commit::CommitSha;
use crate::ids::RunAskId;

/// What is asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "want", rename_all = "snake_case")]
pub enum RunWant {
    /// To be told what the programs of the run printed. The list of outputs is always told.
    Outputs {
        /// The part of one that is wanted beside the list.
        part: Option<WantedOutput>,
    },
    /// To be told in which trees its work can be looked at.
    Trees,
    /// To have a tree opened for the member at the commit of the run's work.
    OpenTree,
    /// To have that tree removed.
    CloseTree,
    /// To be told the names of the files its work is in.
    Files {
        /// What the names are to hold; `None` for all of them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sought: Option<SoughtName>,
    },
    /// To be told whether its work conflicts with its base, and in which files.
    Conflicts,
    /// To have the work it left on the machine deleted. The run is over, and no pull request of it is
    /// open.
    DeleteWork {
        /// The commit its branch is at, when the member agreed to lose the commits that are nowhere else.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loses: Option<CommitSha>,
    },
}

/// One thing a member asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAsk {
    /// Its id, never given to another ask.
    pub id: RunAskId,
    /// The run.
    pub run: RunKey,
    /// What is asked.
    pub want: RunWant,
}

/// What the machine of a run answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum MachineAnswer {
    /// The outputs.
    Outputs {
        /// Those it has of the run.
        outputs: RunOutputs,
        /// The part that was wanted; `None` when none was, and when it has no such output.
        part: Option<OutputPart>,
    },
    /// The trees, as they are once the machine began what was asked.
    Trees {
        /// Where the run's work can be looked at.
        trees: RunTrees,
    },
    /// The files.
    Files {
        /// Those of the tree the run works in.
        files: TreeFiles,
    },
    /// The conflict with the base, as it is once the machine began to reckon it.
    Conflicts {
        /// Whether there is one, and where.
        conflicts: BaseConflicts,
    },
    /// The deletion, as it is once the machine began it.
    Deletion {
        /// How it stands.
        deletion: WorkDeletion,
    },
}

impl RunWant {
    /// Whether `answer` is one to this.
    pub const fn is_answered_by(&self, answer: &MachineAnswer) -> bool {
        match self {
            Self::Outputs { .. } => matches!(answer, MachineAnswer::Outputs { .. }),
            Self::Trees | Self::OpenTree | Self::CloseTree => {
                matches!(answer, MachineAnswer::Trees { .. })
            }
            Self::Files { .. } => matches!(answer, MachineAnswer::Files { .. }),
            Self::Conflicts => matches!(answer, MachineAnswer::Conflicts { .. }),
            Self::DeleteWork { .. } => matches!(answer, MachineAnswer::Deletion { .. }),
        }
    }
}
