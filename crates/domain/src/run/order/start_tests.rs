//! When a run may begin on an item, and what the person is told is in the way.

use time::{Duration, OffsetDateTime};

use super::{AskedStart, ItemDigest, StartRefused, decide_start};
use crate::claim::Claim;
use crate::ids::{ItemId, MemberId};
use crate::review::{ClaimState, PrRef, Review};
use crate::run::order_tests::{KEY, OTHER_KEY, digest, key, machine};
use crate::run::start_point::PullWay;
use crate::run::story::{PublishedStory, Story};
use crate::run::{
    KeptRun, KeptSteps, OpenRun, PullTaken, RunItem, RunItems, RunReport, RunStanding, RunState,
};
use crate::testing::{ALICE, BOB, at, claim};

/// When every run of these tests was last reported.
const REPORTED: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

/// A run of `member` in `state`, last reported at the start of these tests, that claimed item 42
/// `claimed` minutes after it.
fn run(member: MemberId, state: RunState, claimed: Option<i64>) -> KeptRun {
    KeptRun {
        run: key(KEY),
        member,
        report: RunReport {
            seq: 1,
            standing: RunStanding {
                state,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![RunItem {
                item: ItemId(42),
                claimed_at: claimed.map(at),
            }])
            .unwrap(),
            machine: Some(machine()),
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        },
        started_at: REPORTED,
        reported_at: REPORTED,
        ended_at: state.is_over().then_some(REPORTED),
        steps: KeptSteps::default(),
        changed: None,
        turned_seq: 0,
    }
}

fn at_work() -> StartRefused {
    StartRefused::AtWork {
        run: key(KEY),
        machine: Some(machine()),
    }
}

/// The runs as they are read, `claim` on the item they work on.
fn open(runs: &[KeptRun], claim: Option<&Claim>) -> Vec<OpenRun> {
    let open = |run: &KeptRun| OpenRun {
        run: run.clone(),
        claim: claim.cloned(),
    };
    runs.iter().map(open).collect()
}

/// Alice asks for a run from the base, on item 42, that said `seen`.
fn asked(seen: &ItemDigest) -> AskedStart<'_> {
    AskedStart {
        by: ALICE,
        item: ItemId(42),
        seen,
        from: None,
    }
}

#[test]
fn a_run_begins_only_when_no_other_of_the_member_is_at_work_on_the_item() {
    let half_an_hour = REPORTED + Duration::minutes(30);
    let held = claim(42, ALICE, &[], 3);
    let decide = |held: Option<&Claim>, runs: &[KeptRun], now| {
        let seen = digest("a");
        decide_start(&asked(&seen), held, &open(runs, held), &digest("a"), now)
    };
    assert_eq!(decide(None, &[], REPORTED), Ok(()));
    for state in RunState::ALL {
        let goes_on = !matches!(
            state,
            RunState::WaitingForPerson
                | RunState::Merged
                | RunState::Rejected
                | RunState::Answered
                | RunState::Failed
                | RunState::Stopped
        );
        let runs = [run(ALICE, state, None)];
        let heard = if goes_on { Err(at_work()) } else { Ok(()) };
        assert_eq!(decide(None, &runs, half_an_hour), heard, "{state}");
        let silent = decide(None, &runs, half_an_hour + Duration::SECOND);
        assert_eq!(silent, Ok(()), "{state}, silent, and the item is free");
        let works = goes_on && state != RunState::Preparing;
        let held_by = StartRefused::Held { by: ALICE };
        let in_the_way = if works { at_work() } else { held_by };
        let long_after = decide(Some(&held), &runs, REPORTED + Duration::days(2));
        assert_eq!(long_after, Err(in_the_way), "{state}, and the item is held");
    }
}

#[test]
fn a_run_begins_only_on_an_item_nobody_holds_and_that_is_as_the_person_saw_it() {
    let (seen, other) = (digest("a"), digest("b"));
    let now = REPORTED + Duration::days(30);
    let decide = |holder: Option<MemberId>, runs: &[KeptRun], is: &ItemDigest| {
        let held = holder.map(|holder| claim(42, holder, &[], 3));
        let held = held.as_ref();
        decide_start(&asked(&seen), held, &open(runs, held), is, now)
    };
    let implementing = |claimed| [run(ALICE, RunState::Implementing, claimed)];
    for holder in [ALICE, BOB] {
        let held = Err(StartRefused::Held { by: holder });
        assert_eq!(decide(Some(holder), &[], &seen), held);
    }
    assert_eq!(
        decide(Some(ALICE), &implementing(Some(3)), &seen),
        Err(at_work()),
        "the claim is the run's own"
    );
    assert_eq!(
        decide(Some(BOB), &implementing(Some(3)), &seen),
        Err(StartRefused::Held { by: BOB }),
        "the claim was taken over from the run"
    );
    assert_eq!(decide(None, &[], &other), Err(StartRefused::Changed));
}

#[test]
fn the_members_own_claim_lets_a_run_go_on_in_the_pull_request_it_has_in_review_and_in_no_other_way()
{
    let pull = |number: u64| PrRef::parse(&format!("acme/widgets#{number}")).unwrap();
    let in_review = |holder| {
        let review = Review::new([pull(12)].into(), at(5), false).unwrap();
        Claim {
            state: ClaimState::InReview(review),
            ..claim(42, holder, &[], 3)
        }
    };
    let owned = Claim {
        run: Some(OTHER_KEY.to_owned()),
        ..in_review(ALICE)
    };
    let held = |by| Err(StartRefused::Held { by });
    let of_the_waiting = Claim {
        run: Some(KEY.to_owned()),
        ..in_review(ALICE)
    };
    let beside_it = || Err(StartRefused::InReview { pull: pull(12) });
    let (go_on, seen) = (PullWay::GoOn, "a");
    let works = [run(ALICE, RunState::Implementing, None)];
    let waits_with = |number| {
        let mut waits = run(ALICE, RunState::WaitingForPerson, None);
        waits.report.story = Some(PublishedStory {
            story: Story::new("Round the bill", "Cents get lost.", &[], &[]).unwrap(),
            pull: pull(number),
            shared: false,
        });
        [waits]
    };
    let (waits_there, waits_elsewhere) = (waits_with(12), waits_with(13));
    let on_another_item = |runs: &[KeptRun]| {
        let moved = |run: &KeptRun| {
            let mut run = run.clone();
            let item = RunItem {
                item: ItemId(43),
                claimed_at: None,
            };
            run.report.items = RunItems::new(vec![item]).unwrap();
            run
        };
        runs.iter().map(moved).collect::<Vec<_>>()
    };
    let (works_beside, waits_beside) = (on_another_item(&works), on_another_item(&waits_there));
    let waits = || {
        Err(StartRefused::PullTaken(PullTaken {
            pull: pull(12),
            run: key(KEY),
            machine: Some(machine()),
            waits: true,
        }))
    };
    for (what, claim, runs, from, is, decided) in [
        (
            "in it",
            in_review(ALICE),
            &[][..],
            Some((12, go_on)),
            seen,
            Ok(()),
        ),
        (
            "the item changed",
            in_review(ALICE),
            &[],
            Some((12, go_on)),
            "b",
            Err(StartRefused::Changed),
        ),
        (
            "beside it",
            in_review(ALICE),
            &[],
            Some((12, PullWay::Beside)),
            seen,
            beside_it(),
        ),
        (
            "from the base",
            in_review(ALICE),
            &[],
            None,
            seen,
            held(ALICE),
        ),
        (
            "in another pull request",
            in_review(ALICE),
            &[],
            Some((13, go_on)),
            seen,
            held(ALICE),
        ),
        (
            "the claim is a run's",
            owned,
            &[],
            Some((12, go_on)),
            seen,
            held(ALICE),
        ),
        (
            "a run is at work",
            in_review(ALICE),
            &works,
            Some((12, go_on)),
            seen,
            Err(at_work()),
        ),
        (
            "a run waits with it",
            in_review(ALICE),
            &waits_there,
            Some((12, go_on)),
            seen,
            waits(),
        ),
        (
            "a run waits with it and has the claim",
            of_the_waiting,
            &waits_there,
            Some((12, go_on)),
            seen,
            waits(),
        ),
        (
            "a run waits with it, and another member took the item over",
            in_review(BOB),
            &waits_there,
            Some((12, go_on)),
            seen,
            held(BOB),
        ),
        (
            "a run waits with another one",
            in_review(ALICE),
            &waits_elsewhere,
            Some((12, go_on)),
            seen,
            Ok(()),
        ),
        (
            "a run is at work on another item",
            in_review(ALICE),
            &works_beside,
            Some((12, go_on)),
            seen,
            Ok(()),
        ),
        (
            "a run on another item waits with it",
            in_review(ALICE),
            &waits_beside,
            Some((12, go_on)),
            seen,
            waits(),
        ),
        (
            "a run waits with it, beside it",
            in_review(ALICE),
            &waits_there,
            Some((12, PullWay::Beside)),
            seen,
            beside_it(),
        ),
        (
            "another member's",
            in_review(BOB),
            &[],
            Some((12, go_on)),
            seen,
            held(BOB),
        ),
    ] {
        let from = from.map(|(number, way)| (pull(number), way));
        let seen = digest("a");
        let asked = AskedStart {
            from: from.as_ref().map(|(pull, way)| (pull, *way)),
            ..asked(&seen)
        };
        let runs = open(runs, Some(&claim));
        let answer = decide_start(&asked, Some(&claim), &runs, &digest(is), at(9));
        assert_eq!(answer, decided, "{what}");
    }
}
