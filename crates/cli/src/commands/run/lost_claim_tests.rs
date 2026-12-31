//! What the person of a run is told whose claim is not what it went by any more.

use serde_json::{Value, json};

use yw_run::{PublicationPhase, RunKey};

use super::super::super::journal::record::tests::attempt;
use super::super::super::journal::record::{Beginning, CiOutcome, RunThen};
use super::super::super::sample::{published, record};
use super::*;

/// When the claims of the run were made, by its record.
const BEFORE: &str = "2026-01-02T03:04:05Z";
const SINCE: &str = "2026-01-02T04:00:00Z";
const AGAIN: &str = "yw run resume r-0123456789ab";

/// The claim of `holder` on `item`, made at that time, as the server lists it.
fn claim(item: u64, holder: &str, claimed_at: &str) -> Value {
    json!({
        "item": {
            "id": item, "ref": null, "title": "Round the bill", "status": "open", "repo": null,
            "unlisted_remote": null, "created_by": "alice", "created_at": BEFORE,
        },
        "claim": {
            "item": item, "holder": holder, "session_id": 1, "host": "laptop", "areas": [],
            "claimed_at": claimed_at, "renewed_at": SINCE, "last_seen": SINCE, "state": "working",
        },
    })
}

fn a_runs(item: u64) -> Value {
    let mut held = claim(item, "alice", SINCE);
    held["claim"]["run"] = json!("r-00000000000a");
    held
}

/// Its pull request is open.
fn shown() -> Record {
    published(CiOutcome::Accepted, false)
}

/// It published nothing, and has its claim to give up once it is stopped.
fn unshown() -> Record {
    let mut record = record(vec![], true);
    record.primary_ownership = serde_json::from_value(json!({
        "session_id": 1, "claimed_at": BEFORE,
    }))
    .unwrap();
    record
}

/// It works with the code of a fork that another run had.
fn with_fork_code() -> Record {
    let from = RunThen {
        run: RunKey::parse("r-00000000000b").unwrap(),
        from: None,
        fork_code: true,
    };
    Record {
        beginning: Some(Beginning::Run(from)),
        ..unshown()
    }
}

/// Its process ended while it pushed.
fn pushing() -> Record {
    Record {
        publication: Some(attempt("Bills were a cent off.", PublicationPhase::Push)),
        ..unshown()
    }
}

/// What is told of a run that needs its claim on the item to be so, with these claims there, of which the
/// `stale` ones are not live.
fn told(record: &Record, item: u64, needs: Needs<'_>, live: &[Value], stale: &[Value]) -> String {
    let status = json!({"live": live, "stale": stale, "holds": []});
    let status = serde_json::from_value(status).unwrap();
    let me = Handle::parse("alice").unwrap();
    let claims = Claims {
        status: &status,
        me: &me,
    };
    let mut links = record.primary.iter().chain(&record.related);
    let link = links.find(|link| link.item.get() == item).unwrap();
    let lost = claims.lost(link, None, needs).unwrap();
    let failure = claims.does_not_go_on(record, link.item, &lost, AGAIN);
    assert_eq!(failure.code, "run_claim_changed");
    failure.message
}

#[test]
fn a_run_that_lost_a_claim_says_whose_it_is_now_and_by_which_commands_the_work_goes_on() {
    let beside = "yw run 1 --pull 7 --beside.";
    let stop = "yw run stop r-0123456789ab";
    let from = "yw run 1 --from r-0123456789ab.";
    let release = "yw release 1";
    let own = || claim(1, "alice", BEFORE);
    let again = || claim(1, "alice", SINCE);
    for (record, item, live, says, never) in [
        (shown(), 1, vec![], vec!["nobody holds #1", beside], release),
        (
            shown(),
            1,
            vec![claim(1, "bob", SINCE)],
            vec!["bob holds #1 now", "Once bob releases #1", beside],
            release,
        ),
        (
            shown(),
            1,
            vec![a_runs(1)],
            vec!["run r-00000000000a has #1", "yw run status"],
            "--beside",
        ),
        (
            shown(),
            1,
            vec![again()],
            vec!["a newer one", release, beside],
            stop,
        ),
        (
            unshown(),
            1,
            vec![again()],
            vec!["a newer one", stop, release, from],
            "--pull",
        ),
        (
            unshown(),
            1,
            vec![claim(1, "bob", SINCE)],
            vec![stop, "Once bob releases #1", from],
            release,
        ),
        (
            unshown(),
            2,
            vec![own()],
            vec!["nobody holds #2", stop, from],
            release,
        ),
        (
            with_fork_code(),
            1,
            vec![],
            vec!["yw run 1 --from r-0123456789ab --run-fork-code."],
            release,
        ),
        (
            pushing(),
            1,
            vec![],
            vec!["alice/1-work", "push yourself"],
            stop,
        ),
    ] {
        let told = told(&record, item, Needs::Held, &live, &[]);
        for part in says {
            assert!(told.contains(part), "{part}: {told}");
        }
        assert!(!told.contains(never), "{never}: {told}");
    }
}

/// One in review does not go stale, so one that has to be there is recorded again as well.
#[test]
fn a_claim_that_is_still_the_runs_is_put_right_and_the_command_given_again() {
    let pull = "acme/widgets#7".parse().unwrap();
    let there = Needs::InReview(&pull);
    let review = "yw claim review 1 --pr acme/widgets#7, then use yw run resume r-0123456789ab.";
    let own = [claim(1, "alice", BEFORE)];
    let out_of_review = told(&shown(), 1, there, &own, &[]);
    assert!(out_of_review.contains(review), "{out_of_review}");
    assert!(!out_of_review.contains("yw claim 1"), "{out_of_review}");
    let also_stale = told(&shown(), 1, there, &[], &own);
    assert!(also_stale.contains("yw claim 1"), "{also_stale}");
    assert!(also_stale.contains(review), "{also_stale}");
}
