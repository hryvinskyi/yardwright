//! How far an item's work got: the stage each event moves it to, bound to its claim state.

use std::collections::BTreeSet;

use crate::event::samples::{ITEM, one_of_each};
use crate::event::{EventKind, StageChanged};
use crate::item::{ChangeReason, ItemStatus, Stage, returns_work, stage_after};
use crate::testing::ALICE;

const STAGES: [Stage; 5] = [
    Stage::Open,
    Stage::Claimed,
    Stage::InReview,
    Stage::ReadyForQa,
    Stage::Closed,
];

#[test]
fn a_stage_goes_only_with_the_claim_states_it_is_bound_to() {
    let rows: [(Stage, &[ItemStatus]); 5] = [
        (Stage::Open, &[ItemStatus::Open]),
        (Stage::Claimed, &[ItemStatus::Claimed]),
        (Stage::InReview, &[ItemStatus::Claimed]),
        (Stage::ReadyForQa, &[ItemStatus::Claimed]),
        (Stage::Closed, &[ItemStatus::Done, ItemStatus::Dropped]),
    ];
    let statuses = [
        ItemStatus::Open,
        ItemStatus::Claimed,
        ItemStatus::Done,
        ItemStatus::Dropped,
    ];
    for (stage, admitted) in rows {
        for status in statuses {
            assert_eq!(
                stage.admits(status),
                admitted.contains(&status),
                "{stage:?} with {status:?}"
            );
        }
    }
}

fn sample(name: &str) -> EventKind {
    one_of_each()
        .into_iter()
        .find(|kind| kind.name() == name)
        .unwrap_or_else(|| panic!("no sample {name}"))
}

fn moved_by_a_member(to: Stage) -> EventKind {
    EventKind::StageChanged(StageChanged {
        item: ITEM,
        by: ALICE,
        reason: ChangeReason::parse("checked by the team").unwrap(),
        from: Stage::Claimed,
        to,
        from_tracker: false,
    })
}

#[test]
fn each_claim_event_moves_the_stage_to_one_that_agrees_with_the_claim_state_it_leaves() {
    // (stage before, event, stage after, claim state the event leaves the item in)
    let rows: Vec<(Stage, EventKind, Stage, ItemStatus)> = vec![
        (
            Stage::Open,
            sample("claimed"),
            Stage::Claimed,
            ItemStatus::Claimed,
        ),
        (
            Stage::InReview,
            sample("released"),
            Stage::Open,
            ItemStatus::Open,
        ),
        (
            Stage::ReadyForQa,
            sample("force_released"),
            Stage::Open,
            ItemStatus::Open,
        ),
        (
            Stage::Claimed,
            sample("released_stale"),
            Stage::Open,
            ItemStatus::Open,
        ),
        (
            Stage::Claimed,
            sample("review_started"),
            Stage::InReview,
            ItemStatus::Claimed,
        ),
        (
            Stage::InReview,
            sample("review_started"),
            Stage::InReview,
            ItemStatus::Claimed,
        ),
        (
            Stage::ReadyForQa,
            sample("review_started"),
            Stage::ReadyForQa,
            ItemStatus::Claimed,
        ),
        (
            Stage::InReview,
            sample("review_ended"),
            Stage::Claimed,
            ItemStatus::Claimed,
        ),
        (
            Stage::ReadyForQa,
            sample("review_ended"),
            Stage::Claimed,
            ItemStatus::Claimed,
        ),
        (
            Stage::InReview,
            sample("areas_handed_on"),
            Stage::ReadyForQa,
            ItemStatus::Claimed,
        ),
        (
            Stage::Claimed,
            sample("completed"),
            Stage::Closed,
            ItemStatus::Done,
        ),
        (
            Stage::InReview,
            sample("completed_by_merge"),
            Stage::Closed,
            ItemStatus::Done,
        ),
        (
            Stage::ReadyForQa,
            sample("completed_by_close"),
            Stage::Closed,
            ItemStatus::Done,
        ),
        (
            Stage::Open,
            sample("item_dropped"),
            Stage::Closed,
            ItemStatus::Dropped,
        ),
        (
            Stage::Closed,
            sample("item_reopened"),
            Stage::Claimed,
            ItemStatus::Claimed,
        ),
        (
            Stage::Claimed,
            moved_by_a_member(Stage::ReadyForQa),
            Stage::ReadyForQa,
            ItemStatus::Claimed,
        ),
        (
            Stage::ReadyForQa,
            moved_by_a_member(Stage::Claimed),
            Stage::Claimed,
            ItemStatus::Claimed,
        ),
        (
            Stage::Claimed,
            moved_by_a_member(Stage::InReview),
            Stage::InReview,
            ItemStatus::Claimed,
        ),
    ];
    for (before, event, expected, status) in &rows {
        let after = stage_after(*before, event);
        assert_eq!(after, *expected, "{before:?} then {}", event.name());
        assert!(
            after.admits(*status),
            "{} leaves {after:?} with {status:?}",
            event.name()
        );
    }
}

#[test]
fn work_goes_back_when_it_is_claimed_again_reopened_or_handed_back_and_not_with_a_takeover() {
    for (event, goes_back) in [
        (sample("claimed"), true),
        (sample("item_reopened"), true),
        (sample("review_ended"), true),
        (moved_by_a_member(Stage::Claimed), true),
        (moved_by_a_member(Stage::ReadyForQa), false),
        (sample("taken_over"), false),
        (sample("review_started"), false),
        (sample("completed"), false),
        (sample("qa_told"), false),
    ] {
        assert_eq!(returns_work(&event), goes_back, "{event:?}");
    }
}

/// The kinds the table moves the stage on: every other kind leaves it where it is.
const MOVING: [&str; 13] = [
    "claimed",
    "released",
    "force_released",
    "released_stale",
    "review_started",
    "review_ended",
    "areas_handed_on",
    "completed",
    "completed_by_merge",
    "completed_by_close",
    "item_dropped",
    "item_reopened",
    "stage_changed",
];

#[test]
fn every_other_kind_of_event_leaves_the_stage_where_it_is() {
    let moving: BTreeSet<&str> = MOVING.into_iter().collect();
    let mut walked = 0;
    for kind in one_of_each() {
        if moving.contains(kind.name()) {
            continue;
        }
        walked += 1;
        for stage in STAGES {
            assert_eq!(
                stage_after(stage, &kind),
                stage,
                "{stage:?} then {}",
                kind.name()
            );
        }
    }
    assert!(walked > 50, "the walk covered {walked} kinds");
}
