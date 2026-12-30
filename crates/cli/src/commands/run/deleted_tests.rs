use yw_domain::run::start_point::PullWay;
use yw_run::Step;

use super::*;
use crate::commands::run::journal::record::{Beginning, CiOutcome};
use crate::commands::run::sample::{
    answered, asked_for_in_a_pull, begun_in_a_pull, published, record,
};

/// The record of a run that holds a worktree of the pool.
fn with_a_lease(record: &Record) -> Record {
    let at = "2026-01-02T03:04:05Z";
    let mut written = serde_json::to_value(record).unwrap();
    written["lease"] = serde_json::json!({
        "session": 5, "path": "/home/alice/widgets-1", "checkout": "/home/alice/widgets", "item": 1,
        "purpose": "run r-0123456789ab", "machine": "0123456789abcdef0123456789abcdef",
        "pool": "0123456789abcdef0123456789abcdef", "worktree": "widgets-1",
        "taken_at": at, "recorded_at": at,
    });
    serde_json::from_value(written).unwrap()
}

#[test]
fn only_a_run_that_is_over_and_holds_nothing_has_work_to_delete() {
    let over = record(vec![Step::Stopped], true);
    for (run, refused) in [
        (record(Vec::new(), true), Some("run_not_over")),
        (published(CiOutcome::Accepted, false), Some("run_not_over")),
        (answered(false), Some("run_not_over")),
        (with_a_lease(&over), Some("run_holds_worktree")),
        (answered(true), None),
        (over, None),
    ] {
        let state = run.progress.run.state().clone();
        let code = is_left(&run).err().map(|failure| failure.code);
        assert_eq!(code.as_deref(), refused, "{state:?}");
    }
}

/// The run was asked to go on in the pull request, or to begin beside it.
fn asked_for(way: PullWay) -> Record {
    let mut run = record(vec![Step::Stopped], true);
    let mut asked = asked_for_in_a_pull();
    if let Beginning::Pull(then) = &mut asked {
        then.asked.way = way;
    }
    run.beginning = Some(asked);
    run
}

#[test]
fn a_run_that_went_on_in_a_pull_request_leaves_its_branch_and_asks_after_that_pull_request() {
    let own = record(vec![Step::Stopped], true);
    let mut in_it = begun_in_a_pull();
    in_it.beginning = Some(asked_for_in_a_pull());
    for (run, is_its_own, asks) in [
        (own, true, false),
        (published(CiOutcome::Accepted, false), true, true),
        (asked_for(PullWay::Beside), true, false),
        (asked_for(PullWay::GoOn), false, true),
        (in_it, false, true),
    ] {
        let began = &run.beginning;
        assert_eq!(own_branch(&run).is_some(), is_its_own, "{began:?}");
        let pulls: Vec<_> = pulls_of(&run).iter().map(ToString::to_string).collect();
        let asked: &[&str] = if asks { &["acme/widgets#7"] } else { &[] };
        assert_eq!(pulls, asked, "{began:?}");
    }
}
