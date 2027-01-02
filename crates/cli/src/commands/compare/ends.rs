//! What the end of a run says of the attempt that it was.

use yw_comparison::{By, End, Price};
use yw_run::{Failure, Limit, Run, Spent, State};
use yw_run_local::Stage;

use crate::commands::run::cause;

/// What is known of an attempt once its agents are done.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Known {
    /// It brought work, which is to be judged.
    Work,
    /// It ended without that.
    Ended(End),
}

/// What the end of `run` says, whose last stage was `last`.
pub(super) fn known_of(run: &Run, last: Option<Stage>) -> Known {
    let undetermined = |why: &str| {
        Known::Ended(End::Undetermined {
            why: why.to_owned(),
        })
    };
    if let Some(why) = run.held_up() {
        return Known::Ended(End::Environment {
            why: why.to_owned(),
        });
    }
    if run.awaits_agents().is_some() {
        return undetermined("it was left waiting for other agents");
    }
    match run.state() {
        State::Publishing => Known::Work,
        State::Failed(failure) => Known::Ended(end_of(failure, last)),
        State::WaitingForAnswer(_) => Known::Ended(End::NotAccepted {
            by: By::Person,
            why: "its agent asked a question, and nobody was there to answer it".to_owned(),
        }),
        State::Stopped => Known::Ended(End::Stopped),
        State::Preparing => undetermined("it was left while its tree was made ready"),
        State::Implementing(_) => undetermined("it was left while its agent worked"),
        State::Checking | State::Rechecking => undetermined("it was left while it was checked"),
        State::Reviewing | State::LookingOver => undetermined("it was left while it was reviewed"),
        State::Answered => undetermined("it ended with an answer and no work"),
        State::WaitingForCi(_)
        | State::WaitingForPerson(_)
        | State::Merged(_)
        | State::Rejected(_) => undetermined("it says that its work was published"),
    }
}

fn end_of(failure: &Failure, last: Option<Stage>) -> End {
    let not_accepted = |by: By| End::NotAccepted {
        by,
        why: cause(failure, true),
    };
    match failure {
        Failure::NothingAdded
        | Failure::NoRoundsLeft
        | Failure::NoAttemptsLeft(_)
        | Failure::ReviewerChangedTheWork => not_accepted(By::Itself),
        Failure::Limit(Limit::Time | Limit::RoleTime | Limit::Budget | Limit::Tokens) => {
            not_accepted(By::Limit)
        }
        Failure::Limit(Limit::UnknownTokens) | Failure::AgentFailed => End::Undetermined {
            why: cause(failure, true),
        },
        // An agent that committed by itself and an environment that lost the work look alike.
        Failure::WorkChanged(why) => End::Undetermined { why: why.clone() },
        Failure::Broken(why) if last.is_some_and(is_an_agents) => {
            End::Undetermined { why: why.clone() }
        }
        Failure::Broken(why) => End::Environment { why: why.clone() },
    }
}

/// Whether an agent works in the `stage`.
fn is_an_agents(stage: Stage) -> bool {
    match stage {
        Stage::Implementing | Stage::Reviewing => true,
        Stage::Workspace
        | Stage::Preparing
        | Stage::Checking
        | Stage::Rechecking
        | Stage::BeforePush
        | Stage::Publishing
        | Stage::Ci
        | Stage::Rescuing
        | Stage::Cleanup => false,
    }
}

/// What the work of the agents cost.
pub(super) fn price_of(spent: Spent) -> Price {
    let money = |money: yw_run::Money| yw_comparison::Money::from_micros(money.micros());
    match spent.cost() {
        Some(cost) => Price::Known(money(cost)),
        None => Price::AtLeast(money(spent.known_cost())),
    }
}

#[cfg(test)]
#[path = "ends_tests.rs"]
mod tests;
