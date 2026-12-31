//! Which run is in a pull request.

use time::Duration;

use super::deletion_tests::{pull, run};
use super::{OpenRun, PullTaken, RunState};
use crate::testing::{ALICE, at, claim};

#[test]
fn a_run_is_in_its_pull_request_while_it_waits_there_or_is_at_work() {
    let last_heard = at(60);
    let (soon, long_after) = (last_heard, last_heard + Duration::days(2));
    let claimed = || Some(claim(42, ALICE, &[], 3));
    for (what, state, claim, now, waits) in [
        (
            "it waits",
            RunState::WaitingForPerson,
            None,
            long_after,
            Some(true),
        ),
        (
            "it is at work",
            RunState::Implementing,
            None,
            soon,
            Some(false),
        ),
        (
            "it is silent on its claim",
            RunState::Implementing,
            claimed(),
            long_after,
            Some(false),
        ),
        (
            "it is silent, and its item is free",
            RunState::Implementing,
            None,
            long_after,
            None,
        ),
    ] {
        let run = run(state);
        let taken = waits.map(|waits| PullTaken {
            pull: pull(7),
            run: run.run.clone(),
            machine: None,
            waits,
        });
        let runs = [OpenRun { run, claim }];
        assert_eq!(PullTaken::by(&pull(7), &runs, now), taken, "{what}");
        assert_eq!(
            PullTaken::by(&pull(8), &runs, now),
            None,
            "{what}, elsewhere"
        );
    }
}
