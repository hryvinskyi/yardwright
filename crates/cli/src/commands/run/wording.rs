//! Why a run stopped or waits, in words. Free text can hold what a program printed, so it is shown
//! only where the journal is known to keep that out.

use yw_run::{Failure, Limit, State, Unfinished};

use super::journal::record::Record;

/// Why the run stopped or waits, for the person who runs it; none when its state says all there is.
pub(super) fn why(record: &Record) -> Option<String> {
    let run = &record.progress.run;
    match (run.state(), run.held_up()) {
        (State::Failed(failure), _) => Some(cause(failure, record.safe_diagnostics)),
        (_, Some(why)) if record.safe_diagnostics => Some(why.to_owned()),
        (_, Some(_)) => Some("see its private records".to_owned()),
        (State::WaitingForPerson(_), None) => run
            .unfinished()
            .map(|why| format!("its work {}", unfinished(why, record))),
        (
            State::Preparing
            | State::Implementing(_)
            | State::Checking
            | State::Reviewing
            | State::Publishing
            | State::Rechecking
            | State::LookingOver
            | State::WaitingForAnswer(_)
            | State::WaitingForCi(_)
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Stopped,
            None,
        ) => None,
    }
}

/// How work the pull request lacks ended.
pub(super) fn unfinished(why: &Unfinished, record: &Record) -> String {
    match why {
        Unfinished::Stopped => "was stopped".to_owned(),
        Unfinished::Failed(failure) => failed(failure, record.safe_diagnostics),
    }
}

/// That work failed, and why.
pub(super) fn failed(failure: &Failure, safe: bool) -> String {
    format!("failed: {}", cause(failure, safe))
}

/// Why the run may not start an agent, for `limit`.
pub(super) fn spent(limit: Limit) -> String {
    cause(&Failure::Limit(limit), true)
}

fn cause(failure: &Failure, safe: bool) -> String {
    match failure {
        Failure::Limit(Limit::Time) => "its time was up",
        Failure::Limit(Limit::RoleTime) => "its agent exceeded the role timeout",
        Failure::Limit(Limit::Budget) => "its budget was spent",
        Failure::Limit(Limit::Tokens) => "its token budget was spent",
        Failure::Limit(Limit::UnknownTokens) => "its token usage is unknown",
        Failure::NoRoundsLeft => "the work was still sent back when its fix rounds were spent",
        Failure::ReviewerChangedTheWork => "the reviewer changed the work",
        Failure::AgentFailed => {
            "the agent did not return a usable response; see its private records"
        }
        Failure::WorkChanged(why) if safe => return format!("{why}; the worktree was kept"),
        Failure::Broken(why) if safe => return why.clone(),
        Failure::WorkChanged(_) => "the work changed; the worktree was kept",
        Failure::Broken(_) => "see its private records",
    }
    .to_owned()
}
