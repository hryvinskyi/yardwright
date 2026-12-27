//! The steps a run takes from one state to the next, and the ones that end it.

use yw_run::{Failure as RunFailure, Limit, Run, Spent, Step};

/// The run after `step`; a step its state cannot take ends it.
pub(super) fn settle(run: &Run, step: Step) -> Run {
    stepped(run, step, Spent::default())
}

pub(super) fn stepped(run: &Run, step: Step, spent: Spent) -> Run {
    match run.after(step, spent) {
        Ok(next) => next,
        Err(refused) => run
            .after(
                Step::Failed(RunFailure::Broken(refused.to_string())),
                Spent::default(),
            )
            .unwrap_or_else(|_| run.clone()),
    }
}

pub(super) fn broken(why: String) -> Step {
    Step::Failed(RunFailure::Broken(why))
}

pub(super) fn limit_reached(limit: Limit) -> Step {
    Step::Failed(RunFailure::Limit(limit))
}
