//! Metadata safe to retain and show in the run's public diagnostics.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use yw_run::{
    AgentProfile, Answer, Decision, Failure, Limit, LookedOver, Run, State, Step, Unfinished,
};

/// A unit of work measured independently of other stages and any pauses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Creates the assigned tree and records the claim.
    Workspace,
    /// Runs any preparation commands in the assigned tree.
    Preparing,
    /// Runs one implementer turn.
    Implementing,
    /// Checks the implementation.
    Checking,
    /// Runs independent review.
    Reviewing,
    /// Checks code again after its evidence became stale.
    Rechecking,
    /// Runs trusted commands before publication.
    BeforePush,
    /// Publishes an approved commit.
    Publishing,
    /// Waits for the forge's checks on the published commit.
    Ci,
    /// Commits work left when the run ended.
    Rescuing,
    /// Removes a standalone tree after its branch is safe.
    Cleanup,
}

impl Stage {
    /// The stage that performs work in a run state.
    pub const fn of(state: &State) -> Option<Self> {
        match state {
            State::Preparing => Some(Self::Preparing),
            State::Implementing(_) => Some(Self::Implementing),
            State::Checking => Some(Self::Checking),
            State::Reviewing | State::LookingOver => Some(Self::Reviewing),
            State::Rechecking => Some(Self::Rechecking),
            State::Publishing => Some(Self::Publishing),
            State::WaitingForAnswer(_)
            | State::WaitingForCi(_)
            | State::WaitingForPerson(_)
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Failed(_)
            | State::Stopped => None,
        }
    }
}

/// The metadata of one stage attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageMetric {
    /// The work attempted.
    pub stage: Stage,
    /// The number of fix rounds that had already started.
    pub round: u32,
    /// Elapsed work in milliseconds. Unknown for an interrupted stage.
    pub duration_ms: Option<u64>,
    /// The program that the agent of this attempt works in; none where no agent works, and in what an older
    /// yw wrote down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// The configured model override, if there was one.
    pub configured_model: Option<String>,
    /// A single model explicitly reported by the host.
    pub reported_model: Option<String>,
    /// Usage explicitly reported for this attempt.
    pub tokens: Option<u64>,
    /// Cost explicitly reported for this attempt, in millionths of a dollar.
    pub cost_micros: Option<u64>,
    /// How this attempt ended, or whether it is still running.
    pub result: StageResult,
}

impl StageMetric {
    /// Records intent without guessing time or usage before the result is available. The `agent` at work is
    /// told by the name of its program and its profile.
    pub fn started(stage: Stage, round: u32, agent: Option<(&str, &AgentProfile)>) -> Self {
        Self {
            stage,
            round,
            duration_ms: None,
            program: agent.map(|(program, _)| program.to_owned()),
            configured_model: agent.and_then(|(_, profile)| profile.model.clone()),
            reported_model: None,
            tokens: None,
            cost_micros: None,
            result: StageResult::Running,
        }
    }

    /// Records the elapsed work and sanitized result of an attempt.
    #[must_use]
    pub fn finished(mut self, took: Duration, result: StageResult) -> Self {
        self.duration_ms = Some(u64::try_from(took.as_millis()).unwrap_or(u64::MAX));
        self.result = result;
        self
    }

    pub(crate) fn agent_answer(&mut self, model: Option<String>, answer: &Answer) {
        self.reported_model = model;
        self.tokens = answer.tokens;
        self.cost_micros = answer.cost.map(yw_run::Money::micros);
    }
}

/// A stage report travels with the checkpoint recording the run state.
pub enum StageEvent {
    /// The attempt will begin after its intent is saved.
    Started(StageMetric),
    /// The attempt returned and its outcome can be saved.
    Finished(StageMetric),
}

/// A result safe to show even when a command printed secrets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageResult {
    /// A stage was about to execute when last recorded.
    Running,
    /// A prior process did not record an outcome.
    Interrupted,
    /// The stage completed successfully.
    Passed,
    /// The stage had nothing to judge.
    Skipped,
    /// The implementer asked a question.
    Asked,
    /// A check failed or a reviewer requested changes.
    ChangesRequested,
    /// The commit needs fresh evidence.
    RecheckRequired,
    /// An agent did not provide a usable response.
    AgentFailed,
    /// The work no longer matches the expected state.
    WorkChanged,
    /// The reviewer edited the work.
    ReviewerChangedWork,
    /// The run reached its overall time limit.
    TimeLimit,
    /// The current agent exceeded its configured timeout.
    RoleTimeout,
    /// The run exhausted its cost allowance.
    BudgetLimit,
    /// The run exhausted its token allowance.
    TokenLimit,
    /// Usage could not be determined under a configured cap.
    UsageUnknown,
    /// No more fix rounds remain, or no attempts of the step that judges.
    RoundsExhausted,
    /// Something other than the work kept a command from judging it.
    HeldUp,
    /// A stage failed.
    Failed,
    /// The run was stopped.
    Stopped,
    /// An external result needs reconciliation.
    Pending,
}

impl StageResult {
    /// The result of a transition, without any text from child processes.
    pub fn step(step: &Step) -> Self {
        match step {
            Step::Asked(_) => Self::Asked,
            Step::NothingToCheck => Self::Skipped,
            Step::Checked(checks) if !checks.passed() => Self::ChangesRequested,
            Step::Reviewed(review) if review.decision() != Decision::Approve => {
                Self::ChangesRequested
            }
            Step::Rebased(_) | Step::Recheck => Self::RecheckRequired,
            Step::Conflicts(_) => Self::ChangesRequested,
            Step::Failed(failure) => Self::failure(failure),
            Step::CutOff => Self::AgentFailed,
            // An answer that says nothing is that of an agent which ended before its answer.
            Step::Explained { text, .. } if text.trim().is_empty() => Self::AgentFailed,
            Step::HeldUp(_) => Self::HeldUp,
            Step::Stopped => Self::Stopped,
            Step::Assigned(_)
            | Step::AssignedIn { .. }
            | Step::Prepared(_)
            | Step::Implemented
            | Step::Explained { .. }
            | Step::LeftAsItWas
            | Step::Answered(_)
            | Step::Told(_)
            | Step::TakenUp(_)
            | Step::LookOver(_)
            | Step::GoesBack(_)
            | Step::WentBack { .. }
            | Step::BroughtIn
            | Step::Checked(_)
            | Step::Reviewed(_)
            | Step::Published(_)
            | Step::AwaitsCi
            | Step::Unanswered
            | Step::Merged
            | Step::Closed => Self::Passed,
        }
    }

    /// How the work of `run` ended, also where its pull request stays open; none while it goes on.
    pub fn ended(run: &Run) -> Option<Self> {
        if let Some(failure) = run.failure() {
            return Some(Self::failure(failure));
        }
        let is_left_to_its_person = matches!(run.state(), State::WaitingForPerson(_))
            && matches!(run.unfinished(), Some(Unfinished::Stopped));
        let is_stopped = is_left_to_its_person || *run.state() == State::Stopped;
        is_stopped.then_some(Self::Stopped)
    }

    /// The result of a stage that began when the run was `before` and led to `run` by a step of the result
    /// `of_step`. A review that the run's person asked for ends by itself: why the work before it ended
    /// is no result of it.
    pub fn of_stage(before: &Run, run: &Run, of_step: Self) -> Self {
        if before.review_request().is_none() {
            return Self::ended(run).unwrap_or(of_step);
        }
        match run.looked_over() {
            Some(LookedOver::Failed(failure)) => Self::failure(failure),
            Some(LookedOver::Stopped) => Self::Stopped,
            Some(LookedOver::Judged(_)) | None => of_step,
        }
    }

    /// Classifies a failure without its free-text payload.
    pub const fn failure(failure: &Failure) -> Self {
        match failure {
            Failure::Limit(Limit::Time) => Self::TimeLimit,
            Failure::Limit(Limit::RoleTime) => Self::RoleTimeout,
            Failure::Limit(Limit::Budget) => Self::BudgetLimit,
            Failure::Limit(Limit::Tokens) => Self::TokenLimit,
            Failure::Limit(Limit::UnknownTokens) => Self::UsageUnknown,
            Failure::NoRoundsLeft | Failure::NoAttemptsLeft(_) => Self::RoundsExhausted,
            Failure::ReviewerChangedTheWork => Self::ReviewerChangedWork,
            Failure::WorkChanged(_) => Self::WorkChanged,
            Failure::AgentFailed => Self::AgentFailed,
            Failure::Broken(_) | Failure::NothingAdded => Self::Failed,
        }
    }
}
