//! Where a run stands.

use serde::{Deserialize, Serialize};

use yw_domain::review::PrRef;
use yw_domain::run::RunState;
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::questions::Questions;

use crate::limits::Limit;

/// Where a run stands. Each state before [`State::WaitingForPerson`], and [`State::LookingOver`], names
/// the work to do next, so a run picked up after a crash does the work of its state again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Its tree and its claim are being made ready.
    Preparing,
    /// An agent works on it.
    Implementing(Assignment),
    /// The project's checks run on the agent's work.
    Checking,
    /// Another agent reviews work that passed the checks.
    Reviewing,
    /// Approved work is rebased, pushed and opened as a pull request.
    Publishing,
    /// Checks and review must run again because the prior evidence is stale.
    Rechecking,
    /// The implementer asked these, or the run asks whether its answer is approved, and it waits for the
    /// answer of the person who runs it.
    WaitingForAnswer(Questions),
    /// Its pull request is open, and the forge's checks on the published commit have not all
    /// answered. The run keeps its tree and its claim: work they refuse goes back to the agent.
    WaitingForCi(PrRef),
    /// Its pull request is open, and a person decides.
    WaitingForPerson(PrRef),
    /// Its pull request is open, and a reviewer looks at the work because the person asked for it.
    LookingOver,
    /// Its pull request was merged.
    Merged(PrRef),
    /// Its pull request was closed without a merge.
    Rejected(PrRef),
    /// Its agent answered in words, as its pipeline asks, and there is no work to publish.
    Answered,
    /// It ended before it had done what it was for.
    Failed(Failure),
    /// A person stopped it.
    Stopped,
}

impl State {
    /// Whether the run still works: it has a tree, a claim and limits that count.
    pub const fn is_working(&self) -> bool {
        match self {
            Self::Preparing
            | Self::Implementing(_)
            | Self::Checking
            | Self::Reviewing
            | Self::Publishing
            | Self::Rechecking
            | Self::LookingOver => true,
            Self::WaitingForAnswer(_)
            | Self::WaitingForCi(_)
            | Self::WaitingForPerson(_)
            | Self::Merged(_)
            | Self::Rejected(_)
            | Self::Answered
            | Self::Failed(_)
            | Self::Stopped => false,
        }
    }

    /// Whether the run can still go on: it works, or it waits for an answer, a person's or the
    /// forge's, and keeps its tree and its claim meanwhile.
    pub const fn is_open(&self) -> bool {
        self.is_working() || matches!(self, Self::WaitingForAnswer(_) | Self::WaitingForCi(_))
    }

    /// Whether the work of this state is an agent's, the only work that costs money.
    pub const fn is_an_agents(&self) -> bool {
        matches!(
            self,
            Self::Implementing(_) | Self::Reviewing | Self::LookingOver
        )
    }

    /// The state alone, as others may know it: without who asked for a review, what the agent asked,
    /// where the pull request is or why the run failed.
    pub const fn plain(&self) -> RunState {
        match self {
            Self::Preparing => RunState::Preparing,
            Self::Implementing(_) => RunState::Implementing,
            Self::Checking => RunState::Checking,
            Self::Reviewing | Self::LookingOver => RunState::Reviewing,
            Self::Publishing => RunState::Publishing,
            Self::Rechecking => RunState::Rechecking,
            Self::WaitingForAnswer(_) => RunState::WaitingForAnswer,
            Self::WaitingForCi(_) => RunState::WaitingForCi,
            Self::WaitingForPerson(_) => RunState::WaitingForPerson,
            Self::Merged(_) => RunState::Merged,
            Self::Rejected(_) => RunState::Rejected,
            Self::Answered => RunState::Answered,
            Self::Failed(_) => RunState::Failed,
            Self::Stopped => RunState::Stopped,
        }
    }

    /// The stable name.
    pub const fn name(&self) -> &'static str {
        self.plain().name()
    }
}

/// What the agent is asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Assignment {
    /// The work item: the first step of the pipeline, and the first that does work.
    Item,
    /// A later step of the pipeline, in the session that did the ones before it.
    NextStep,
    /// Make the checks that failed pass.
    FailedChecks,
    /// Fix what the forge's checks refuse in the published commit.
    RefusedOnForge,
    /// Answer the review's findings.
    Findings,
    /// Go on with the answer to its questions.
    Answers,
    /// Do what the person who runs the work says.
    Words,
    /// Change the answer of the step as the person who read it asks.
    Changes,
    /// Settle the conflicts between the work and what comes into its branch.
    Conflicts,
}

/// Why the work of a run whose pull request is open ended before the forge's checks accepted it.
/// The pull request stands as it was last published, and waits for a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unfinished {
    /// The work could not go on.
    Failed(Failure),
    /// A person stopped it.
    Stopped,
}

/// Why a run ended without a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// It reached a limit.
    Limit(Limit),
    /// The work had to go back once more than its fix rounds allow.
    NoRoundsLeft,
    /// This step of its pipeline refused the work as many times as it may.
    NoAttemptsLeft(PipelineName),
    /// The reviewer changed the work, so nobody reviewed what is there.
    ReviewerChangedTheWork,
    /// The worktree or trusted execution context changed, so the work is kept for inspection.
    WorkChanged(String),
    /// The agent did not return a usable result; its output is stored privately.
    AgentFailed,
    /// It added no commit to the work it began from, so there is nothing to propose.
    NothingAdded,
    /// A piece of its work could not be done; the sentence says why.
    Broken(String),
}
