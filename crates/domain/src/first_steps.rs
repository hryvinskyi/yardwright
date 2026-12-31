//! The steps a new member takes until agents work for them: each is seen by what their client, their
//! machine and their runs tell the server, and one that was taken stays taken.

use std::collections::BTreeSet;

use thiserror::Error;

use crate::run::agents::{AgentChoice, MachineAgents};
use crate::run::listener::{MachineLack, RunListener};
use crate::run::{RunReason, RunReport, RunState};

/// A step to the first run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FirstStep {
    /// A client of the member signed in with their token.
    SignedIn,
    /// A machine of theirs listened for what they ask in the browser.
    Listens,
    /// A machine of theirs had agents that could take a run to its pull request.
    AgentReady,
    /// A run of theirs had a pull request.
    PullRequest,
}

/// The text names no step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("that is not a step to the first run")]
pub struct UnknownFirstStep;

impl FirstStep {
    /// Every step, in the order they are taken.
    pub const ALL: [Self; 4] = [
        Self::SignedIn,
        Self::Listens,
        Self::AgentReady,
        Self::PullRequest,
    ];

    /// The stable name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::SignedIn => "signed_in",
            Self::Listens => "listens",
            Self::AgentReady => "agent_ready",
            Self::PullRequest => "pull_request",
        }
    }

    /// Parses a step by its stable name.
    ///
    /// # Errors
    /// [`UnknownFirstStep`] for any other text.
    pub fn parse(text: &str) -> Result<Self, UnknownFirstStep> {
        Self::ALL
            .into_iter()
            .find(|step| step.name() == text)
            .ok_or(UnknownFirstStep)
    }

    /// The steps its member took, by what `listener` says.
    pub fn shown_by_listener(listener: &RunListener) -> BTreeSet<Self> {
        let mut taken = BTreeSet::from([Self::SignedIn, Self::Listens]);
        if Unready::of(listener).is_none() {
            taken.insert(Self::AgentReady);
        }
        taken
    }

    /// The steps the member whose run it is took, by what `report` says.
    pub fn shown_by_report(report: &RunReport) -> BTreeSet<Self> {
        if has_pull_request(report) {
            BTreeSet::from([Self::SignedIn, Self::AgentReady, Self::PullRequest])
        } else {
            BTreeSet::from([Self::SignedIn])
        }
    }
}

/// Whether the run has a pull request. One that ended after it had one says so by its story alone.
const fn has_pull_request(report: &RunReport) -> bool {
    match report.standing.state {
        RunState::WaitingForCi
        | RunState::WaitingForPerson
        | RunState::Merged
        | RunState::Rejected => true,
        RunState::Preparing
        | RunState::Implementing
        | RunState::Checking
        | RunState::Rechecking
        | RunState::Reviewing
        | RunState::Publishing
        | RunState::WaitingForAnswer
        | RunState::Answered
        | RunState::Failed
        | RunState::Stopped => report.story.is_some(),
    }
}

/// Why no run on a machine that listens would come to a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unready {
    /// The machine lacks what opens one.
    Lacks(MachineLack),
    /// None of its agents can work: why those of a run that names no profile cannot.
    NoAgent(RunReason),
    /// It does not say which agents it has.
    Untold,
}

impl Unready {
    /// What stands in the way on the machine of `listener`; `None` when nothing does.
    pub fn of(listener: &RunListener) -> Option<Self> {
        if let Some(lack) = listener.lacks.first() {
            return Some(Self::Lacks(*lack));
        }
        let Some(MachineAgents { usual, profiles }) = &listener.agents else {
            return Some(Self::Untold);
        };
        let is_ready = |choice: &AgentChoice| matches!(choice, AgentChoice::Ready(_));
        match usual {
            AgentChoice::Ready(_) => None,
            AgentChoice::Unready(_) if profiles.all().values().any(is_ready) => None,
            AgentChoice::Unready(why) => Some(Self::NoAgent(why.clone())),
        }
    }
}

#[cfg(test)]
#[path = "first_steps_tests.rs"]
mod tests;
