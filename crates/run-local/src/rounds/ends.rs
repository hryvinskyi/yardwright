//! What came of a piece of work and what it took, as the rules of a run take them.

use yw_run::{Answer, Conflict, Failure, Limit, Run, Spent, Step, StepRefused, Worked};

use crate::checks::CheckedOutcome;
use crate::launch::{Launched, Outcome};
use crate::metrics::StageMetric;
use crate::trees::TreeError;

/// The accounting is independent of the command's verdict and later tree checks.
pub(super) fn agent_outcome(
    launched: Launched,
    metric: &mut StageMetric,
) -> (Result<Answer, Step>, Spent) {
    let took = elapsed(launched.took);
    let result = match launched.outcome {
        Outcome::Answered(answer) => {
            metric.agent_answer(launched.reported_model, &answer);
            let spent = Spent::agent(took, answer.cost, answer.tokens);
            return (Ok(answer), spent);
        }
        Outcome::IsolationRefused { reason, answer } => {
            if let Some(answer) = &answer {
                metric.agent_answer(launched.reported_model, answer);
            }
            let spent = answer.map_or_else(
                || Spent::time(took),
                |answer| Spent::agent(took, answer.cost, answer.tokens),
            );
            return (Err(Step::Failed(Failure::WorkChanged(reason))), spent);
        }
        Outcome::OutOfTime => limit(Limit::Time),
        Outcome::RoleTimedOut => limit(Limit::RoleTime),
        Outcome::Stopped => Step::Stopped,
        Outcome::NotRun(why) => broken(why),
    };
    (Err(result), Spent::agent(took, None, None))
}

/// The run after `step`. A step its state cannot take, which no round makes, ends it.
pub(super) fn apply(run: &Run, step: Step, spent: Spent) -> Run {
    taken_or_ended(run, run.after(step, spent), spent)
}

/// The run after a `step` of its agent, as [`apply`] has it, with the turn written down that ended by it.
pub(super) fn apply_agents(run: &Run, step: Step, spent: Spent, worked: Worked) -> Run {
    taken_or_ended(run, run.after_agent(step, spent, worked), spent)
}

fn taken_or_ended(run: &Run, taken: Result<Run, StepRefused>, spent: Spent) -> Run {
    match taken {
        Ok(next) => next,
        Err(refused) => run
            .after(Step::Failed(Failure::Broken(refused.to_string())), spent)
            .unwrap_or_else(|_| run.clone()),
    }
}

pub(super) fn broken(why: String) -> Step {
    Step::Failed(Failure::Broken(why))
}

pub(super) fn check_failure(outcome: CheckedOutcome) -> Step {
    match outcome {
        CheckedOutcome::OutOfTime => limit(Limit::Time),
        CheckedOutcome::Stopped => Step::Stopped,
        CheckedOutcome::WorkChanged(why) => Step::Failed(Failure::WorkChanged(why)),
        CheckedOutcome::NotRun(why) | CheckedOutcome::NotIgnored(why) => broken(why),
        CheckedOutcome::HeldUp(why) => Step::HeldUp(why),
        CheckedOutcome::Ran(_) => broken("required commands did not prove the work".to_owned()),
    }
}

/// What came of a merge that leaves these conflicts.
pub(super) fn brought(left: Result<Vec<Conflict>, TreeError>) -> Step {
    match left {
        Ok(conflicts) if conflicts.is_empty() => Step::BroughtIn,
        Ok(conflicts) => Step::Conflicts(conflicts),
        Err(error) => tree_failure(error),
    }
}

pub(super) fn tree_failure(error: TreeError) -> Step {
    let why = error.diagnostic().into_owned();
    // The work is committed then, and nobody has to look at the tree.
    Step::Failed(if matches!(error, TreeError::NotIgnored { .. }) {
        Failure::Broken(why)
    } else {
        Failure::WorkChanged(why)
    })
}

pub(super) fn agent_commit() -> Step {
    Step::Failed(Failure::WorkChanged(
        "the implementer changed the branch commit".to_owned(),
    ))
}

pub(super) fn limit(limit: Limit) -> Step {
    Step::Failed(Failure::Limit(limit))
}

/// The time the run has left, as a process is given it.
pub(super) fn time_left(run: &Run) -> std::time::Duration {
    time_left_after(run, Spent::default())
}

/// The time the run has left once it accounted for `spent` too.
pub(super) fn time_left_after(run: &Run, spent: Spent) -> std::time::Duration {
    run.limits()
        .time_left(run.spent().plus(spent))
        .try_into()
        .unwrap_or_default()
}

/// How long something took, as a run counts it.
pub(super) fn elapsed(took: std::time::Duration) -> time::Duration {
    time::Duration::try_from(took).unwrap_or(time::Duration::MAX)
}
