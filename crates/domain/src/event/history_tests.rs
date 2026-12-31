//! What each kind of event says about an item's history: which items it names, and whether it is
//! kept for good or pruned with the rest of the log.

use std::collections::BTreeSet;

use super::samples::{ITEM, OTHER, one_of_each, parsed_names};
use super::*;
use crate::ids::ThreadId;

#[test]
fn the_samples_hold_one_event_of_every_kind_the_parser_knows() {
    let sampled: BTreeSet<String> = one_of_each()
        .iter()
        .map(|kind| kind.name().to_owned())
        .collect();
    assert_eq!(sampled, parsed_names());
}

#[test]
fn every_kind_round_trips_under_its_name() {
    for kind in one_of_each() {
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(value["kind"], kind.name());
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, kind, "{}", kind.name());
    }
}

#[test]
fn a_field_change_is_stored_with_its_author_reason_and_each_fields_old_and_new_value() {
    let changed = one_of_each()
        .into_iter()
        .find(|kind| kind.name() == "item_changed")
        .unwrap();
    assert_eq!(
        serde_json::to_value(&changed).unwrap(),
        serde_json::json!({
            "kind": "item_changed",
            "payload": {
                "item": 4,
                "by": 1,
                "reason": "triaged with the team",
                "changes": [{"field": "severity", "before": null, "after": "S2"}],
            },
        })
    );
}

/// Every kind that is part of an item's history: its field changes, order, holds, notes, files, links,
/// drops, stage moves, evidence, checks and publication, its dependencies, the lifecycle of the claims on
/// it, and every event its pull requests are read from; and what became of the labels it names.
const KEPT: [&str; 37] = [
    "label_changed",
    "item_created",
    "item_updated",
    "item_changed",
    "item_moved",
    "hold_set",
    "hold_lifted",
    "note_added",
    "note_changed",
    "note_removed",
    "file_attached",
    "file_removed",
    "linked",
    "unlinked",
    "item_dropped",
    "stage_changed",
    "evidence_given",
    "qa_told",
    "item_published",
    "dependency_added",
    "dependency_removed",
    "claimed",
    "released",
    "completed",
    "completed_by_merge",
    "completed_by_close",
    "review_started",
    "review_ended",
    "pr_merged",
    "pr_closed",
    "pr_dropped",
    "item_reopened",
    "taken_over",
    "force_released",
    "released_stale",
    "areas_handed_on",
    "claim_passed",
];

#[test]
fn an_items_history_is_kept_for_good_and_every_other_kind_is_pruned() {
    for kind in one_of_each() {
        assert_eq!(
            kind.kept(),
            KEPT.contains(&kind.name()),
            "{} kept",
            kind.name()
        );
    }
}

/// The kinds that name no item.
const NAME_NONE: [&str; 36] = [
    "label_changed",
    "message_posted",
    "settings_changed",
    "acked",
    "slot_taken",
    "slot_renewed",
    "slot_queued",
    "slot_left",
    "slot_offered",
    "slot_offer_lapsed",
    "slot_released",
    "slot_expired",
    "slot_force_released",
    "slot_stalled",
    "slot_resumed",
    "slot_stall_taken_over",
    "member_removed",
    "project_changed",
    "member_role_changed",
    "member_joined",
    "invitation_made",
    "invitation_withdrawn",
    "project_ending",
    "project_kept",
    "pruned",
    "thread_deleted",
    "hook_reported",
    "feedback_given",
    "pr_state_reported",
    "pr_head_changed",
    "worktree_taken",
    "worktree_released",
    "run_moved",
    "candidate_moved",
    "document_changed",
    "note_reacted",
];

/// The kinds that name two items: both ends of a link, a dependency, a drop into another item, a
/// collision or an area passing between two claims.
const NAME_TWO: [&str; 11] = [
    "dependency_added",
    "dependency_removed",
    "linked",
    "unlinked",
    "item_dropped",
    "overlap_found",
    "overlap_ordered",
    "yield_requested",
    "area_handed_over",
    "wait_withdrawn",
    "yield_unescalated",
];

#[test]
fn each_kind_names_the_items_whose_history_it_belongs_to() {
    for kind in one_of_each() {
        let name = kind.name();
        let named: BTreeSet<ItemId> = kind.items().into_iter().collect();
        let expected = if NAME_NONE.contains(&name) {
            BTreeSet::new()
        } else if NAME_TWO.contains(&name) {
            BTreeSet::from([ITEM, OTHER])
        } else {
            BTreeSet::from([ITEM])
        };
        assert_eq!(named, expected, "{name}");
        assert_eq!(
            kind.items().len(),
            named.len(),
            "{name} names an item twice"
        );
    }
}

#[test]
fn a_conversation_or_an_escalation_that_is_about_no_item_names_none() {
    let unattached = EventKind::ThreadStarted(ThreadStarted {
        thread: ThreadId(7),
        author: None,
        item: None,
    });
    assert!(unattached.items().is_empty());
    let thread = EventKind::Escalated(Escalated {
        subject: crate::escalation::EscalationSubject::Thread(ThreadId(7)),
        by: crate::testing::ALICE,
        by_dibs: true,
    });
    assert!(thread.items().is_empty());
}
