//! The columns of the board, and the one an item somebody holds stands in.

use serde::Serialize;

use yw_domain::item::{Hold, Stage};
use yw_domain::run::turn::RunStands;
use yw_domain::run::{RunStanding, RunState};

use crate::ui::item::holds::needs_person;

/// Where a card stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::ui::kanban) enum Column {
    /// It can be claimed now.
    Ready,
    /// It cannot be claimed now.
    Waiting,
    /// A claim works on it.
    Working,
    /// Checks judge the work of a run.
    Checks,
    /// Its claim waits in a pull request, or its run has the work reviewed.
    Review,
    /// Its claim or its run waits for a person, or its last run answered and the answer waits for one.
    NeedsYou,
    /// Its claim is handed over to QA.
    Qa,
    /// It is completed.
    History,
}

impl Column {
    /// The column of an item somebody holds, with the managed run at work on it when there is one.
    /// What was handed to QA stays there whatever holds it; before that, a hold only a person lifts
    /// comes first, as nothing moves until they do. A run at work knows better than the claim how
    /// far it got; one that is over says nothing any more.
    pub(super) fn of_claimed(stage: Stage, holds: &[Hold], run: Option<&RunStanding>) -> Self {
        if stage == Stage::ReadyForQa {
            Self::Qa
        } else if holds.iter().any(needs_person) {
            Self::NeedsYou
        } else if let Some(at_work) = run.and_then(Self::of_run) {
            at_work
        } else if stage == Stage::InReview {
            Self::Review
        } else {
            Self::Working
        }
    }

    /// Where a run at work puts its item; `None` for one that is over.
    const fn of_run(run: &RunStanding) -> Option<Self> {
        match run.stands() {
            RunStands::Over => None,
            RunStands::Waits => Some(Self::NeedsYou),
            RunStands::Works => Some(match run.state {
                RunState::Checking | RunState::Rechecking | RunState::WaitingForCi => Self::Checks,
                RunState::Reviewing | RunState::Publishing => Self::Review,
                RunState::Preparing
                | RunState::Implementing
                | RunState::WaitingForAnswer
                | RunState::WaitingForPerson
                | RunState::Merged
                | RunState::Rejected
                | RunState::Answered
                | RunState::Failed
                | RunState::Stopped => Self::Working,
            }),
        }
    }
}
