//! When the work a run left on its machine may be deleted.

use time::OffsetDateTime;

use super::deletion::WorkStays;
use super::start_point::{Began, BeganFrom, PullWay};
use super::story::{PublishedStory, Story};
use super::{KeptRun, KeptSteps, RunItem, RunItems, RunKey, RunReport, RunStanding, RunState};
use crate::claim::Claim;
use crate::ids::ItemId;
use crate::review::{ClaimState, PrRef, Review};
use crate::testing::{ALICE, at, claim};

pub(super) fn pull(number: u64) -> PrRef {
    pull_named(&format!("acme/widgets#{number}"))
}

fn pull_named(name: &str) -> PrRef {
    PrRef::parse(name).unwrap()
}

/// A run in `state` that published pull request 7, and was over at minute 60 if it is.
pub(super) fn run(state: RunState) -> KeptRun {
    let story = Story::new("Round the bill", "Cents get lost.", &[], &[]).unwrap();
    let items = vec![RunItem {
        item: ItemId(42),
        claimed_at: Some(at(3)),
    }];
    KeptRun {
        run: RunKey::parse("r-0123456789ab").unwrap(),
        member: ALICE,
        report: RunReport {
            seq: 1,
            standing: RunStanding {
                state,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(items).unwrap(),
            machine: None,
            spending: None,
            story: Some(PublishedStory {
                story,
                pull: pull(7),
                shared: false,
            }),
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        },
        started_at: at(0),
        reported_at: at(60),
        ended_at: state.is_over().then(|| at(60)),
        steps: KeptSteps::default(),
        changed: None,
        turned_seq: 0,
    }
}

/// Alice's claim on the item of the run, in review with the pull request.
fn in_review_with(pull: PrRef) -> Claim {
    let review = Review::new([pull].into(), at(70), false).unwrap();
    Claim {
        state: ClaimState::InReview(review),
        ..claim(42, ALICE, &[], 3)
    }
}

#[test]
fn the_work_of_a_run_is_deleted_once_it_is_over_and_no_pull_request_of_it_is_open() {
    let open = || Err(WorkStays::PullOpen { pull: pull(7) });
    for state in RunState::ALL {
        let decided = run(state).may_lose_its_work(&[], None);
        let expected = if state.is_over() {
            Ok(())
        } else {
            Err(WorkStays::GoesOn)
        };
        assert_eq!(decided, expected, "{state}");
    }
    type Read = Option<OffsetDateTime>;
    let of_the_claim = |number| vec![in_review_with(pull(number))];
    for (what, state, claims, read_open, decided) in [
        (
            "opened again, and recorded on the claim",
            RunState::Rejected,
            of_the_claim(7),
            None as Read,
            open(),
        ),
        (
            "another one is on the claim",
            RunState::Rejected,
            of_the_claim(8),
            None,
            Ok(()),
        ),
        (
            "opened again, as the forge says",
            RunState::Rejected,
            Vec::new(),
            Some(at(61)),
            open(),
        ),
        (
            "last read before it was closed",
            RunState::Rejected,
            Vec::new(),
            Some(at(60)),
            Ok(()),
        ),
        (
            "stopped while it was open, which nothing told of since",
            RunState::Stopped,
            Vec::new(),
            Some(at(59)),
            open(),
        ),
        (
            "failed while it was open",
            RunState::Failed,
            Vec::new(),
            Some(at(59)),
            open(),
        ),
        (
            "answered while it was open",
            RunState::Answered,
            Vec::new(),
            Some(at(59)),
            open(),
        ),
        (
            "merged, and still on a claim that has more in review",
            RunState::Merged,
            of_the_claim(7),
            Some(at(61)),
            Ok(()),
        ),
    ] {
        let answer = run(state).may_lose_its_work(&claims, read_open);
        assert_eq!(answer, decided, "{what}");
    }
}

#[test]
fn a_run_that_went_on_in_a_pull_request_and_published_nothing_has_that_pull_request() {
    let open = || Err(WorkStays::PullOpen { pull: pull(7) });
    let on_claim = |name: &str| vec![in_review_with(pull_named(name))];
    for (what, way, claims, read_open, decided) in [
        (
            "it went on in it",
            PullWay::GoOn,
            on_claim("acme/widgets#7"),
            None,
            open(),
        ),
        (
            "no claim has it, and the forge shows it open",
            PullWay::GoOn,
            Vec::new(),
            Some(at(59)),
            open(),
        ),
        (
            "one of that number in another repository is on the claim",
            PullWay::GoOn,
            on_claim("acme/api#7"),
            None,
            Ok(()),
        ),
        (
            "it worked beside it",
            PullWay::Beside,
            on_claim("acme/widgets#7"),
            None,
            Ok(()),
        ),
    ] {
        let mut run = run(RunState::Stopped);
        run.report.story = None;
        run.report.began = Some(Began {
            from: Some(BeganFrom::Pull { pr: pull(7), way }),
            ..Began::default()
        });
        let answer = run.may_lose_its_work(&claims, read_open);
        assert_eq!(answer, decided, "{what}");
    }
}
