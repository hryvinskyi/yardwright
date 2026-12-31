//! When a claim passes to a run and back to its member, and what stays as it was.

use std::collections::BTreeMap;

use time::{Duration, OffsetDateTime};

use super::*;
use crate::handover::ClaimKind;
use crate::ids::{ItemId, SessionId};
use crate::radar::{BranchName, BranchSource, RecordedBranch};
use crate::repo::RepoId;
use crate::review::{ClaimState, Review};
use crate::run::story::{PublishedStory, Story};
use crate::run::{KeptRun, KeptSteps, RunItem, RunItems, RunReport, RunStanding, RunState};
use crate::testing::{ALICE, BOB, at, claim};

const RUN: &str = "r-0123456789ab";
const OTHER: &str = "r-ba9876543210";

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

fn pull(number: u64) -> PrRef {
    PrRef::parse(&format!("acme/widgets#{number}")).unwrap()
}

fn in_review(numbers: &[u64]) -> ClaimState {
    let prs = numbers.iter().map(|number| pull(*number)).collect();
    ClaimState::InReview(Review::new(prs, at(20), false).unwrap())
}

/// alice's claim on item 42 of debt work, in review with pull request 12, claimed at minute 0 and
/// renewed at minute 30.
fn waiting() -> Claim {
    let branch = RecordedBranch {
        branch: BranchName::parse("alice/42-round").unwrap(),
        source: BranchSource::PullRequest(pull(12)),
    };
    Claim {
        state: in_review(&[12]),
        renewed_at: at(30),
        last_seen: at(30),
        kind: ClaimKind::Debt,
        branches: BTreeMap::from([(RepoId::parse("api").unwrap(), branch)]),
        ..claim(42, ALICE, &["api:billing"], 0)
    }
}

fn asking(run: &str, in_pool: bool) -> AskingRun {
    AskingRun {
        run: key(run),
        member: ALICE,
        session: SessionId(if run == RUN { 7 } else { 8 }),
        host: HostName::parse("alice-mac").unwrap(),
        in_pool,
    }
}

fn seen() -> TakeOn {
    TakeOn {
        claimed_at: at(0),
        renewed_at: at(30),
        pull: pull(12),
    }
}

/// A run of alice's in `state` on the item, heard of at minute 60.
fn working(run: &str, item: u64, state: RunState) -> KeptRun {
    let item = RunItem {
        item: ItemId(item),
        claimed_at: Some(at(0)),
    };
    KeptRun {
        run: key(run),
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
            items: RunItems::new(vec![item]).unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        },
        started_at: at(60),
        reported_at: at(60),
        ended_at: None,
        steps: KeptSteps::default(),
        changed: None,
        turned_seq: 0,
    }
}

/// A run of alice's on the item that waits for her with the pull request.
fn waiting_with(run: &str, item: u64, number: u64) -> KeptRun {
    let mut waits = working(run, item, RunState::WaitingForPerson);
    waits.report.story = Some(PublishedStory {
        story: Story::new("Round the bill", "Cents get lost.", &[], &[]).unwrap(),
        pull: pull(number),
        shared: false,
    });
    waits
}

#[test]
fn a_claim_passes_to_one_run_with_its_areas_its_start_and_its_pull_request() {
    for (in_pool, owner, second_refused) in [
        (true, Some(RUN), TakeOnRefused::OwnedByRun),
        (false, None, TakeOnRefused::Changed),
    ] {
        let first = asking(RUN, in_pool);
        let expected = Claim {
            session: first.session,
            host: first.host.clone(),
            run: owner.map(str::to_owned),
            renewed_at: at(60),
            last_seen: at(60),
            ..waiting()
        };
        let take = |claim: &Claim, asking: &AskingRun, now: OffsetDateTime| {
            decide_take_on(Some(claim), &[], asking, &seen(), now)
        };
        let passed = |changed| {
            Ok(Passed {
                claim: expected.clone(),
                changed,
            })
        };
        assert_eq!(take(&waiting(), &first, at(60)), passed(true), "{in_pool}");
        let again = take(&expected, &first, at(61));
        assert_eq!(again, passed(false), "{in_pool}: the request sent again");
        let second = take(&expected, &asking(OTHER, in_pool), at(61));
        assert_eq!(second, Err(second_refused), "{in_pool}: another run");
    }
}

#[test]
fn a_claim_that_is_not_as_its_member_saw_it_does_not_pass_to_a_run() {
    let not_recorded = || TakeOnRefused::NotRecorded { pull: pull(12) };
    let of_bob = TakeOnRefused::HolderOnly(HolderOnly::NotHolder { member: BOB });
    let changed = |change: fn(&mut Claim)| {
        let mut claim = waiting();
        change(&mut claim);
        Some(claim)
    };
    for (current, refused) in [
        (None, HolderOnly::NoClaim.into()),
        (changed(|claim| claim.member = BOB), of_bob),
        (
            changed(|claim| claim.run = Some(OTHER.to_owned())),
            TakeOnRefused::OwnedByRun,
        ),
        (
            changed(|claim| claim.state = ClaimState::Working),
            not_recorded(),
        ),
        (
            changed(|claim| claim.state = in_review(&[13])),
            not_recorded(),
        ),
        (
            changed(|claim| claim.claimed_at = at(1)),
            TakeOnRefused::Changed,
        ),
        (
            changed(|claim| claim.renewed_at = at(31)),
            TakeOnRefused::Changed,
        ),
    ] {
        let decided = decide_take_on(current.as_ref(), &[], &asking(RUN, true), &seen(), at(60));
        assert_eq!(decided, Err(refused), "{current:?}");
    }
}

#[test]
fn another_run_of_the_member_at_work_or_waiting_with_that_pull_request_keeps_the_claim_from_passing()
 {
    let waits_there = TakeOnRefused::PullTaken(PullTaken {
        pull: pull(12),
        run: key(OTHER),
        machine: None,
        waits: true,
    });
    let at_work = TakeOnRefused::AtWork {
        run: key(OTHER),
        machine: None,
    };
    for (run, refused) in [
        (working(OTHER, 42, RunState::Implementing), Some(at_work)),
        (working(OTHER, 43, RunState::Implementing), None),
        (waiting_with(OTHER, 42, 12), Some(waits_there.clone())),
        (waiting_with(OTHER, 43, 12), Some(waits_there)),
        (waiting_with(OTHER, 42, 13), None),
        (waiting_with(RUN, 42, 12), None),
        (working(RUN, 42, RunState::Preparing), None),
    ] {
        let decided = decide_take_on(
            Some(&waiting()),
            &[OpenRun {
                run: run.clone(),
                claim: None,
            }],
            &asking(RUN, true),
            &seen(),
            at(60),
        );
        let outcome = decided.map(|passed| passed.changed);
        assert_eq!(outcome, refused.map_or(Ok(true), Err), "{run:?}");
    }
}

#[test]
fn a_run_gives_back_the_claim_it_owns_once_and_never_one_taken_since() {
    let owned = |run: &str| Claim {
        run: Some(run.to_owned()),
        ..waiting()
    };
    let back = |current: Option<&Claim>| decide_pass_back(current, ALICE, &key(RUN), at(0));
    let stands = |claim: Claim, changed| Ok(Passed { claim, changed });
    assert_eq!(back(Some(&owned(RUN))), stands(waiting(), true));
    assert_eq!(back(Some(&waiting())), stands(waiting(), false));
    let of_another = owned(OTHER);
    assert_eq!(back(Some(&of_another)), stands(of_another.clone(), false));

    let anew = Claim {
        claimed_at: at(0) + Duration::SECOND,
        ..owned(RUN)
    };
    let of_bob = Claim {
        member: BOB,
        ..owned(RUN)
    };
    assert_eq!(back(Some(&anew)), Err(HolderOnly::NoClaim));
    assert_eq!(back(None), Err(HolderOnly::NoClaim));
    let not_holder = HolderOnly::NotHolder { member: BOB };
    assert_eq!(back(Some(&of_bob)), Err(not_holder));
}
