//! Why a run stopped or waits, in words. Free text can hold what a program printed, so it is shown
//! only where the journal is known to keep that out.

use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{Decision, Failure, Limit, LookedOver, State, Unfinished};

use super::journal::record::Record;

/// Why the run stopped or waits, and what is left of it at the remote, for the person who runs it; none when its
/// state says all there is.
pub(super) fn why(record: &Record) -> Option<String> {
    let run = &record.progress.run;
    match (run.state(), run.held_up()) {
        (State::Failed(failure), _) => {
            let cause = cause(failure, record.safe_diagnostics);
            Some(match left(record) {
                Some(left) => format!("{cause}; {left}"),
                None => cause,
            })
        }
        (State::Stopped, None) => left(record),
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
            | State::Answered,
            None,
        ) => None,
    }
}

/// Where the commit of a run stays that is over and has no pull request.
pub(super) fn left(record: &Record) -> Option<String> {
    let left = record.left.as_ref()?;
    Some(format!(
        "its branch {} is at the remote with commit {}, and no pull request shows it",
        left.branch, left.commit
    ))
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

/// How a review ended that the person of a run asked for, as the end of a sentence about it.
pub(super) fn looked_over(ended: &LookedOver, safe: bool) -> String {
    match ended {
        LookedOver::Judged(review) => {
            let found = match review.findings().len() {
                0 => String::new(),
                1 => ": 1 finding".to_owned(),
                many => format!(": {many} findings"),
            };
            match review.decision() {
                Decision::Approve => format!("approves the work{found}"),
                Decision::Revise => format!("wants changes{found}"),
            }
        }
        LookedOver::Failed(failure) => format!("was not done: {}", cause(failure, safe)),
        LookedOver::Stopped => "was stopped".to_owned(),
    }
}

/// Why the run may not start an agent, for `limit`.
pub(super) fn spent(limit: Limit) -> String {
    cause(&Failure::Limit(limit), true)
}

/// How the person of a run publishes the work on its `branch` without it.
pub(super) fn by_hand(branch: &BranchName) -> String {
    format!("The work is on the branch {branch} of this machine, which you can push yourself.")
}

/// What a command that begins from the work of the run in `record` says of the code of a fork which that run
/// worked with.
pub(super) fn with_its_code(record: &Record) -> &'static str {
    if record.works_with_fork_code() {
        " --run-fork-code"
    } else {
        ""
    }
}

/// The new run that takes the work of the one in `record` up beside `pull`, which shows it, and the command
/// that begins it. The item has to be free for that.
pub(super) fn a_run_beside(record: &Record, pull: &PrRef) -> String {
    let (item, code) = (record.item(), with_its_code(record));
    format!(
        "a new run beside {pull} by yw run {item} --pull {} --beside{code}",
        pull.number()
    )
}

/// The same for a person who has the item with the open `pull`: they give it up first.
pub(super) fn released_for_a_run_beside(record: &Record, pull: &PrRef) -> String {
    format!(
        "release the item by yw release {} and begin {}",
        record.item(),
        a_run_beside(record, pull)
    )
}

/// The new run that takes the work of the one in `record` up from its commits, once that one is stopped, and
/// the command that begins it.
pub(super) fn a_run_from_its_work(record: &Record) -> String {
    let (key, item) = (record.progress.run.key(), record.item());
    let code = with_its_code(record);
    format!(
        "a new one from its work by yw run {item} --from {key}{code}. Where it left no commit, use yw run {item}"
    )
}

/// How the work of the run in `record` goes on, whose pull request is open and which may start no agent any
/// more. Its own item is in review there.
pub(super) fn without_its_agent(record: &Record) -> String {
    let run = &record.progress.run;
    let key = run.key();
    let branch = run.workplace().map(|place| &place.branch);
    let its_branch = branch.map_or_else(
        || "the branch of its pull request".to_owned(),
        |branch| format!("its branch {branch}"),
    );
    let code = with_its_code(record);
    format!(
        "Go on by hand on {its_branch}, or have a run of another item begin from its pull request by yw run <ITEM> --from {key}{code}."
    )
}

/// Why a run failed; what programs may have printed only where the journal is `safe` to show.
pub(in crate::commands) fn cause(failure: &Failure, safe: bool) -> String {
    match failure {
        Failure::Limit(Limit::Time) => "its time was up",
        Failure::Limit(Limit::RoleTime) => "its agent exceeded the role timeout",
        Failure::Limit(Limit::Budget) => "its budget was spent",
        Failure::Limit(Limit::Tokens) => "its token budget was spent",
        Failure::Limit(Limit::UnknownTokens) => "its token usage is unknown",
        Failure::NoRoundsLeft => "the work was still sent back when its fix rounds were spent",
        Failure::NoAttemptsLeft(step) => {
            return format!("step '{step}' refused the work as many times as its attempts allow");
        }
        Failure::ReviewerChangedTheWork => "the reviewer changed the work",
        Failure::AgentFailed => {
            "the agent did not return a usable response; see its private records"
        }
        Failure::NothingAdded => "it added no commit to the work it began from",
        Failure::WorkChanged(why) if safe => return format!("{why}; the worktree was kept"),
        Failure::Broken(why) if safe => return why.clone(),
        Failure::WorkChanged(_) => "the work changed; the worktree was kept",
        Failure::Broken(_) => "see its private records",
    }
    .to_owned()
}
