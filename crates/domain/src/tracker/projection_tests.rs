//! What a published item's changes ask of the tracker, and the board row an item is shown as.

use std::collections::BTreeSet;

use crate::event::{
    Completed, CompletedByClose, CompletedByMerge, EventKind, EvidenceGiven, ItemChanged,
    ItemDropped, ItemPublished, Linked, NoteAdded, Released, StageChanged,
};
use crate::ids::{ItemId, NoteId};
use crate::item::{
    ChangeReason, EvidenceDigest, ExternalRef, FieldChange, ItemField, ItemRepository, ItemState,
    ItemStatus, LinkKind, ModuleName, Priority, Rank, Severity, Stage, Summary, Title, WorkType,
};
use crate::settings::TrackerSettings;
use crate::testing::{ALICE, BOB, at, settings};
use crate::tracker::{BoardFieldName, CloseReason, ColumnName, Effect, RowProjection, effects};

const ITEM: ItemId = ItemId(7);

/// A tracker closing issues `on` completion or evidence, mapping the columns `columns` and the
/// fields `fields` (JSON objects).
fn tracker(on: &str, columns: &str, fields: &str) -> TrackerSettings {
    settings(&format!(
        r#"{{"repos":[{{"id":"widgets","remote":"https://github.com/acme/widgets"}}],
            "lists":{{"modules":["billing"],"environments":["production"],"work_types":["code"]}},
            "tracker":{{"kind":"github",
                        "board":{{"owner":"acme","number":3,"owner_type":"organization"}},
                        "repos":["acme/widgets"],"default_repo":"acme/widgets","reader":"alice",
                        "columns":{columns},"fields":{fields},"close":{{"on":"{on}"}}}}}}"#
    ))
    .tracker()
    .unwrap()
    .clone()
}

fn completion() -> TrackerSettings {
    tracker("completion", "{}", r#"{"module":"Module"}"#)
}

fn digest() -> EvidenceDigest {
    EvidenceDigest::parse(&"d".repeat(64)).unwrap()
}

fn reason() -> ChangeReason {
    ChangeReason::parse("asked by support").unwrap()
}

fn changed(field: ItemField) -> EventKind {
    EventKind::ItemChanged(ItemChanged {
        item: ITEM,
        by: ALICE,
        reason: reason(),
        changes: vec![FieldChange {
            field,
            before: None,
            after: Some("x".to_owned()),
        }],
    })
}

fn released() -> EventKind {
    EventKind::Released(Released {
        item: ITEM,
        member: ALICE,
    })
}

fn evidence() -> EventKind {
    EventKind::EvidenceGiven(EvidenceGiven {
        item: ITEM,
        by: BOB,
        digest: digest(),
        run_checks: false,
    })
}

fn completed() -> EventKind {
    EventKind::Completed(Completed {
        item: ITEM,
        member: BOB,
    })
}

fn close(reason: CloseReason, into: Option<ItemId>) -> Effect {
    Effect::Close { reason, into }
}

fn evidence_comment() -> Effect {
    Effect::EvidenceComment {
        by: BOB,
        digest: digest(),
    }
}

#[test]
fn each_change_of_a_published_item_asks_the_tracker_for_its_own_action() {
    let note = |publish| {
        EventKind::NoteAdded(NoteAdded {
            item: ITEM,
            note: NoteId(5),
            by: ALICE,
            publish,
            from_tracker: false,
        })
    };
    let rows: Vec<(&str, Vec<EventKind>, Stage, Vec<Effect>)> = vec![
        (
            "a stage move updates the row",
            vec![released()],
            Stage::Open,
            vec![Effect::SetFields],
        ),
        (
            "a member's stage move updates the row",
            vec![EventKind::StageChanged(StageChanged {
                item: ITEM,
                by: ALICE,
                reason: reason(),
                from: Stage::InReview,
                to: Stage::ReadyForQa,
                from_tracker: false,
            })],
            Stage::ReadyForQa,
            vec![Effect::SetFields],
        ),
        (
            "an event that moves no stage asks nothing",
            vec![EventKind::Linked(Linked {
                from: ITEM,
                to: ItemId(8),
                kind: LinkKind::Sibling,
                by: ALICE,
            })],
            Stage::Open,
            vec![],
        ),
        (
            "a change of a mapped field updates the row",
            vec![changed(ItemField::Module)],
            Stage::Open,
            vec![Effect::SetFields],
        ),
        (
            "a change of a field the board does not map asks nothing",
            vec![changed(ItemField::Environment)],
            Stage::Open,
            vec![],
        ),
        (
            "a change of a field the board never shows asks nothing",
            vec![changed(ItemField::Title)],
            Stage::Open,
            vec![],
        ),
        (
            "an issue that was just stored updates the row",
            vec![EventKind::ItemPublished(ItemPublished {
                item: ITEM,
                reference: ExternalRef::parse("gh:acme/widgets#42").unwrap(),
            })],
            Stage::Claimed,
            vec![Effect::SetFields],
        ),
        (
            "evidence is posted, then the issue closed",
            vec![evidence()],
            Stage::Closed,
            vec![evidence_comment(), close(CloseReason::Completed, None)],
        ),
        (
            "a published note is posted",
            vec![note(true)],
            Stage::Claimed,
            vec![Effect::NoteComment { note: NoteId(5) }],
        ),
        (
            "a note kept in yw asks nothing",
            vec![note(false)],
            Stage::Claimed,
            vec![],
        ),
        (
            "a drop into another item closes the issue as not planned, naming that item",
            vec![EventKind::ItemDropped(ItemDropped {
                item: ITEM,
                by: ALICE,
                into: Some(ItemId(3)),
                reason: None,
            })],
            Stage::Closed,
            vec![close(CloseReason::NotPlanned, Some(ItemId(3)))],
        ),
        (
            "a completion closes the issue and the row is left to the close",
            vec![completed()],
            Stage::Closed,
            vec![close(CloseReason::Completed, None)],
        ),
        (
            "a completion the tracker made by closing the issue asks nothing",
            vec![EventKind::CompletedByClose(CompletedByClose {
                item: ITEM,
                member: BOB,
            })],
            Stage::Closed,
            vec![],
        ),
    ];
    let tracker = completion();
    for (what, events, stage, expected) in rows {
        assert_eq!(effects(&events, stage, &tracker), expected, "{what}");
    }
}

#[test]
fn closing_on_evidence_leaves_a_completion_open_until_its_evidence() {
    let tracker = tracker("evidence", "{}", "{}");
    let merged = EventKind::CompletedByMerge(CompletedByMerge {
        item: ITEM,
        member: BOB,
    });
    assert_eq!(effects(&[merged], Stage::Closed, &tracker), vec![]);
    let checks = EventKind::EvidenceGiven(EvidenceGiven {
        item: ITEM,
        by: BOB,
        digest: digest(),
        run_checks: true,
    });
    assert!(effects(&[checks], Stage::Closed, &tracker).is_empty());
    assert_eq!(
        effects(&[evidence()], Stage::Closed, &tracker),
        vec![evidence_comment(), close(CloseReason::Completed, None)]
    );
}

#[test]
fn one_change_asks_for_one_row_update_and_one_close_after_its_comments() {
    let tracker = completion();
    assert_eq!(
        effects(
            &[completed(), evidence(), changed(ItemField::Module)],
            Stage::Closed,
            &tracker
        ),
        vec![
            evidence_comment(),
            Effect::SetFields,
            close(CloseReason::Completed, None)
        ]
    );
    assert_eq!(
        effects(
            &[released(), changed(ItemField::Module)],
            Stage::Open,
            &tracker
        ),
        vec![Effect::SetFields]
    );
}

fn state(stage: Stage, status: ItemStatus) -> ItemState {
    ItemState {
        id: ITEM,
        external_ref: Some(ExternalRef::parse("gh:acme/widgets#42").unwrap()),
        title: Title::parse("Rounding in invoices").unwrap(),
        status,
        repository: ItemRepository::Unnamed,
        areas_hint: BTreeSet::new(),
        priority: Priority::default(),
        source_status: None,
        closed: false,
        source: None,
        created_by: ALICE,
        tracker_author: None,
        created_at: at(0),
        severity: Some(Severity::S2),
        module: Some(ModuleName::restore("billing").unwrap()),
        environment: None,
        work_type: Some(WorkType::restore("code").unwrap()),
        summary: Summary::parse("").unwrap(),
        parent: None,
        labels: BTreeSet::new(),
        rank: Rank::parse("V").unwrap(),
        holds: Vec::new(),
        stage,
        evidence: BTreeSet::new(),
        qa: None,
    }
}

fn column(text: &str) -> Option<ColumnName> {
    Some(ColumnName::parse(text).unwrap())
}

#[test]
fn the_row_shows_the_column_of_the_items_stage_and_never_one_for_a_closed_item() {
    let mapped = tracker(
        "completion",
        r#"{"published":"Todo","claimed":"In progress","in_review":"Code review",
            "ready_for_qa":"Ready for QA"}"#,
        "{}",
    );
    let rows = [
        (Stage::Open, ItemStatus::Open, column("Todo")),
        (Stage::Claimed, ItemStatus::Claimed, column("In progress")),
        (Stage::InReview, ItemStatus::Claimed, column("Code review")),
        (
            Stage::ReadyForQa,
            ItemStatus::Claimed,
            column("Ready for QA"),
        ),
        (Stage::Closed, ItemStatus::Done, None),
    ];
    assert_eq!(rows.len(), Stage::ALL.len());
    for (stage, status, expected) in rows {
        assert_eq!(
            RowProjection::of(&state(stage, status), &mapped).column,
            expected,
            "{stage:?}"
        );
    }
    let unmapped = tracker("completion", r#"{"published":"Todo"}"#, "{}");
    assert_eq!(
        RowProjection::of(&state(Stage::Claimed, ItemStatus::Claimed), &unmapped).column,
        None
    );
}

#[test]
fn the_row_shows_each_mapped_field_as_the_item_holds_it_and_no_value_as_none() {
    let tracker = tracker(
        "completion",
        "{}",
        r#"{"severity":"Severity","module":"Area","environment":"Environment"}"#,
    );
    let name = |text: &str| BoardFieldName::parse(text).unwrap();
    assert_eq!(
        RowProjection::of(&state(Stage::Open, ItemStatus::Open), &tracker).fields,
        vec![
            (name("Severity"), Some("S2".to_owned())),
            (name("Area"), Some("billing".to_owned())),
            (name("Environment"), None),
        ]
    );
}
