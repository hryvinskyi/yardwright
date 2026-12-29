//! The item aggregate: the changes it accepts, the events each returns, and the refusals.

use std::collections::BTreeSet;

use crate::event::{
    EventKind, EvidenceGiven, HoldLifted, HoldSet, ItemChanged, ItemDropped, ItemMoved, Linked,
    StageChanged, Unlinked,
};
use crate::ids::{HoldId, ItemId};
use crate::item::{
    ChangeReason, DropReason, Environment, Evidence, EvidenceDigest, Fact, FieldChange, FieldEdit,
    HoldKind, HoldText, Item, ItemChanges, ItemError, ItemField, ItemMilestone, ItemRepository,
    ItemState, ItemStatus, LiftReason, Link, LinkKind, ModuleName, NeedsPerson, Priority, Queued,
    Rank, Severity, Stage, Summary, Title, UntilItem, placement,
};
use crate::label::LabelName;
use crate::review::PrRef;
use crate::testing::{ALICE, BOB, at, settings};

fn stage_of(status: ItemStatus) -> Stage {
    match status {
        ItemStatus::Open => Stage::Open,
        ItemStatus::Claimed => Stage::Claimed,
        ItemStatus::Done | ItemStatus::Dropped => Stage::Closed,
    }
}

/// An item created `id` minutes after the fixed instant, in this claim state.
pub(super) fn item(id: u64, status: ItemStatus) -> Item {
    item_at(id, status, stage_of(status))
}

pub(super) fn item_at(id: u64, status: ItemStatus, stage: Stage) -> Item {
    Item::restore(ItemState {
        id: ItemId(id),
        external_ref: None,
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
        created_at: at(i64::try_from(id).unwrap()),
        severity: None,
        module: None,
        environment: None,
        work_type: None,
        summary: Summary::parse("").unwrap(),
        parent: None,
        labels: BTreeSet::new(),
        rank: Rank::parse("V").unwrap(),
        holds: Vec::new(),
        stage,
        evidence: BTreeSet::new(),
        qa: None,
    })
    .unwrap()
}

fn reason(text: &str) -> ChangeReason {
    ChangeReason::parse(text).unwrap()
}

fn rank(text: &str) -> Rank {
    Rank::parse(text).unwrap()
}

#[test]
fn a_link_is_taken_back_with_its_reason_unless_it_closed_one_of_the_items() {
    for kind in LinkKind::ALL {
        let link = Link {
            from: ItemId(41),
            to: ItemId(40),
            kind,
            by: ALICE,
            at: at(1),
        };
        let why = reason("the work was split another way");
        let taken_back = EventKind::Unlinked(Unlinked {
            from: ItemId(41),
            to: ItemId(40),
            kind,
            by: BOB,
            reason: why.clone(),
        });
        let expected = match kind {
            LinkKind::Same => Err(ItemError::LinkStays),
            LinkKind::FollowUp
            | LinkKind::Sibling
            | LinkKind::Twin
            | LinkKind::FoundAt
            | LinkKind::Differs => Ok(taken_back),
        };
        assert_eq!(link.take_back(BOB, why), expected, "{kind}");
    }
}

#[test]
fn a_change_of_what_an_item_is_part_of_names_both_items_as_people_write_them() {
    let mut item = item(42, ItemStatus::Open);
    let mut change = |edit| {
        let changes = ItemChanges {
            parent: Some(edit),
            ..ItemChanges::default()
        };
        let events = item.edit(changes, ALICE, reason("split up")).unwrap();
        let fields = events.into_iter().flat_map(|event| match event {
            EventKind::ItemChanged(changed) => changed.changes,
            other => panic!("not a change of its fields: {other:?}"),
        });
        (fields.collect::<Vec<_>>(), item.state().parent)
    };
    let recorded = |before: Option<&str>, after: Option<&str>| {
        vec![FieldChange {
            field: ItemField::Parent,
            before: before.map(ToOwned::to_owned),
            after: after.map(ToOwned::to_owned),
        }]
    };
    assert_eq!(
        change(FieldEdit::Set(ItemId(40))),
        (recorded(None, Some("#40")), Some(ItemId(40)))
    );
    assert_eq!(
        change(FieldEdit::Set(ItemId(41))),
        (recorded(Some("#40"), Some("#41")), Some(ItemId(41)))
    );
    assert_eq!(
        change(FieldEdit::Clear),
        (recorded(Some("#41"), None), None)
    );
    assert_eq!(change(FieldEdit::Clear), (vec![], None));
}

#[test]
fn a_stored_item_whose_stage_disagrees_with_its_claim_state_is_refused() {
    let mut state = item(1, ItemStatus::Open).into_state();
    state.stage = Stage::InReview;
    assert_eq!(Item::restore(state).unwrap_err().code(), "stage_mismatch");
}

#[test]
fn an_edit_records_each_changed_field_with_its_old_and_new_value_in_one_change() {
    let lists = settings(r#"{"lists":{"modules":["billing","search"]}}"#)
        .lists()
        .clone();
    let mut item = item(1, ItemStatus::Open);
    let first = ItemChanges {
        module: Some(FieldEdit::Set(ModuleName::parse("search", &lists).unwrap())),
        ..ItemChanges::default()
    };
    item.edit(first, ALICE, reason("first triage")).unwrap();

    let labels: BTreeSet<LabelName> = ["ui", "needs design"]
        .map(|name| LabelName::parse(name).unwrap())
        .into();
    let changes = ItemChanges {
        severity: Some(FieldEdit::Set(Severity::S2)),
        module: Some(FieldEdit::Set(
            ModuleName::parse("billing", &lists).unwrap(),
        )),
        labels: Some(labels.clone()),
        summary: Some(Summary::parse("Totals round half down.").unwrap()),
        priority: Some(Priority::default()),
        ..ItemChanges::default()
    };
    let events = item
        .edit(changes, BOB, reason("seen in production"))
        .unwrap();

    assert_eq!(
        events,
        [EventKind::ItemChanged(ItemChanged {
            item: ItemId(1),
            by: BOB,
            reason: reason("seen in production"),
            changes: vec![
                FieldChange {
                    field: ItemField::Severity,
                    before: None,
                    after: Some("S2".to_owned()),
                },
                FieldChange {
                    field: ItemField::Module,
                    before: Some("search".to_owned()),
                    after: Some("billing".to_owned()),
                },
                FieldChange {
                    field: ItemField::Summary,
                    before: None,
                    after: Some("Totals round half down.".to_owned()),
                },
                FieldChange {
                    field: ItemField::Labels,
                    before: None,
                    after: Some("needs design, ui".to_owned()),
                },
            ],
        })],
        "the priority it already had is no change"
    );
    let state = item.state();
    assert_eq!(state.severity, Some(Severity::S2));
    assert_eq!(
        state.module.as_ref().map(ModuleName::as_str),
        Some("billing")
    );
    assert_eq!(state.summary.as_str(), "Totals round half down.");
    assert_eq!(state.labels, labels);
}

#[test]
fn a_change_is_shown_with_the_starts_of_a_summary_and_any_other_field_whole() {
    let change = |field, text: &str| FieldChange {
        field,
        before: Some(text.to_owned()),
        after: Some(text.to_owned()),
    };
    let long = "s".repeat(601);
    let start = Summary::start_of(&long).into_owned();
    assert_eq!(
        change(ItemField::Summary, &long).shown(),
        change(ItemField::Summary, &start)
    );
    let labels = change(ItemField::Labels, &long);
    assert_eq!(labels.clone().shown(), labels);
}

#[test]
fn an_edit_made_from_a_summary_the_item_no_longer_has_is_refused_whole() {
    let said = |text: &str| Summary::parse(text).unwrap();
    let edit = |has: &str, from: Option<&str>, to: &str| {
        let mut state = item(1, ItemStatus::Open).into_state();
        state.summary = said(has);
        let mut item = Item::restore(state).unwrap();
        let before = item.clone();
        let changes = ItemChanges {
            title: Some(Title::parse("Rounding of refunds").unwrap()),
            summary: Some(said(to)),
            only_from_summary: from.map(said),
            ..ItemChanges::default()
        };
        let edited = item.edit(changes, BOB, reason("clearer"));
        assert_eq!(edited.is_err(), item == before, "refused, nothing changes");
        edited.map(|_| item.state().summary.to_string())
    };
    let meanwhile = Err(ItemError::SummaryEditedMeanwhile);
    let rows = [
        ("Half up.", Some(" Half up.\n"), Ok("Half even.")),
        ("Half down.", Some("Half up."), meanwhile.clone()),
        ("Half down.", Some(""), meanwhile),
        ("", Some(""), Ok("Half even.")),
        ("Half even.", Some("Half up."), Ok("Half even.")),
        ("Half down.", None, Ok("Half even.")),
    ];
    for (has, from, expected) in rows {
        assert_eq!(
            edit(has, from, "Half even."),
            expected.map(ToOwned::to_owned),
            "{has:?} from {from:?}"
        );
    }
}

#[test]
fn clearing_a_field_records_its_old_value_and_none() {
    let mut item = item(1, ItemStatus::Open);
    item.edit(
        ItemChanges {
            severity: Some(FieldEdit::Set(Severity::S1)),
            ..ItemChanges::default()
        },
        ALICE,
        reason("outage"),
    )
    .unwrap();
    let events = item
        .edit(
            ItemChanges {
                severity: Some(FieldEdit::Clear),
                ..ItemChanges::default()
            },
            ALICE,
            reason("not an outage after all"),
        )
        .unwrap();
    let EventKind::ItemChanged(changed) = &events[0] else {
        panic!("{events:?}")
    };
    assert_eq!(
        changed.changes,
        [FieldChange {
            field: ItemField::Severity,
            before: Some("S1".to_owned()),
            after: None,
        }]
    );
    assert_eq!(item.state().severity, None);
}

#[test]
fn an_edit_that_changes_nothing_records_nothing() {
    let mut item = item(1, ItemStatus::Open);
    let before = item.clone();
    let events = item
        .edit(
            ItemChanges {
                title: Some(Title::parse("Rounding in invoices").unwrap()),
                summary: Some(Summary::parse("").unwrap()),
                severity: Some(FieldEdit::Clear),
                ..ItemChanges::default()
            },
            ALICE,
            reason("same again"),
        )
        .unwrap();
    assert!(events.is_empty());
    assert_eq!(item, before);
}

#[test]
fn moving_an_item_before_the_first_changes_only_its_own_rank() {
    let a = rank("F");
    let mut c = item(3, ItemStatus::Open);
    let events = c
        .move_between(None, Some(&a), ALICE, reason("customer waits"), at(1))
        .unwrap();
    let moved_to = c.state().rank.clone();
    assert!(moved_to < a, "{moved_to} < {a}");
    assert_eq!(
        events,
        [EventKind::ItemMoved(ItemMoved {
            item: ItemId(3),
            by: ALICE,
            reason: reason("customer waits"),
            before: rank("V"),
            after: moved_to,
        })]
    );
    let refused = c
        .move_between(
            Some(&rank("b")),
            Some(&rank("a")),
            ALICE,
            reason("x"),
            at(2),
        )
        .unwrap_err();
    assert_eq!(refused.code(), "ranks_out_of_order");
}

fn queue(priorities: &[u8]) -> (Vec<Priority>, Vec<Rank>) {
    let ranks = ["1", "3", "5", "7", "9", "B"];
    (
        priorities
            .iter()
            .map(|p| Priority::new(*p).unwrap())
            .collect(),
        ranks[..priorities.len()].iter().map(|r| rank(r)).collect(),
    )
}

/// The priorities of a queue in order, a new item's priority, and the indexes of the neighbours
/// it goes between.
type Placement<'a> = (&'a [u8], u8, Option<usize>, Option<usize>);

#[test]
fn a_new_item_is_placed_after_the_last_open_item_of_its_priority_or_a_higher_one() {
    // (queue priorities in order, new priority, index of lower neighbour, index of upper)
    let rows: &[Placement<'_>] = &[
        (&[], 2, None, None),
        (&[0, 1, 2, 3], 1, Some(1), Some(2)),
        (&[1, 2], 0, None, Some(0)),
        (&[0, 1, 2], 3, Some(2), None),
        (&[2, 0, 3, 1, 3], 1, Some(3), Some(4)),
    ];
    for (priorities, new, lower, upper) in rows {
        let (priorities_of, ranks) = queue(priorities);
        let queued: Vec<Queued<'_>> = priorities_of
            .iter()
            .zip(&ranks)
            .map(|(priority, rank)| Queued {
                priority: *priority,
                rank,
            })
            .collect();
        let (got_lower, got_upper) = placement(Priority::new(*new).unwrap(), &queued);
        assert_eq!(
            (got_lower, got_upper),
            (lower.map(|i| &ranks[i]), upper.map(|i| &ranks[i])),
            "priority {new} into {priorities:?}"
        );
    }
}

fn pr() -> PrRef {
    PrRef::parse("acme/widgets#42").unwrap()
}

fn held(item: &mut Item, id: u64, kind: HoldKind, text: &str) -> Vec<EventKind> {
    item.hold(
        HoldId(id),
        kind,
        HoldText::parse(text).unwrap(),
        ALICE,
        at(1),
    )
}

#[test]
fn a_merge_lifts_the_hold_waiting_for_it_and_names_itself_as_the_reason() {
    let mut a = item(1, ItemStatus::Open);
    let until_b_merged = HoldKind::UntilItem(UntilItem {
        item: ItemId(2),
        reaches: ItemMilestone::Merged,
    });
    let set = held(&mut a, 10, until_b_merged.clone(), "needs the new rates");
    assert_eq!(
        set,
        [EventKind::HoldSet(HoldSet {
            item: ItemId(1),
            hold: HoldId(10),
            kind: until_b_merged,
            text: HoldText::parse("needs the new rates").unwrap(),
            by: ALICE,
        })]
    );
    held(
        &mut a,
        11,
        HoldKind::NeedsPerson(NeedsPerson {}),
        "legal signs off",
    );

    let lifted = a.apply_fact(&Fact::PrMerged {
        item: ItemId(2),
        pr: pr(),
    });

    assert_eq!(
        lifted,
        [EventKind::HoldLifted(HoldLifted {
            item: ItemId(1),
            hold: HoldId(10),
            by: None,
            reason: LiftReason::PrMerged {
                item: ItemId(2),
                pr: pr(),
            },
        })]
    );
    let left: Vec<HoldId> = a.state().holds.iter().map(|hold| hold.id).collect();
    assert_eq!(left, [HoldId(11)]);
}

#[test]
fn a_hold_needing_a_person_is_lifted_by_no_fact_and_by_any_member() {
    let mut a = item(1, ItemStatus::Open);
    held(
        &mut a,
        11,
        HoldKind::NeedsPerson(NeedsPerson {}),
        "legal signs off",
    );
    for fact in [
        Fact::ItemCompleted { item: ItemId(2) },
        Fact::PrMerged {
            item: ItemId(2),
            pr: pr(),
        },
    ] {
        assert!(a.apply_fact(&fact).is_empty());
    }
    assert_eq!(a.state().holds.len(), 1);
    let lifted = a
        .lift(HoldId(11), BOB, reason("legal signed"), at(9))
        .unwrap();
    assert_eq!(
        lifted,
        [EventKind::HoldLifted(HoldLifted {
            item: ItemId(1),
            hold: HoldId(11),
            by: Some(BOB),
            reason: LiftReason::Member {
                reason: reason("legal signed"),
            },
        })]
    );
    assert!(a.state().holds.is_empty());
    assert_eq!(
        a.lift(HoldId(11), BOB, reason("again"), at(10))
            .unwrap_err()
            .code(),
        "hold_not_found"
    );
}

#[test]
fn a_same_link_drops_the_newer_item_into_the_older_whichever_way_it_is_asked() {
    for older_asks in [true, false] {
        let mut a = item(1, ItemStatus::Open);
        let mut b = item(2, ItemStatus::Open);
        let events = if older_asks {
            a.link(&mut b, LinkKind::Same, ALICE, at(5)).unwrap()
        } else {
            b.link(&mut a, LinkKind::Same, ALICE, at(5)).unwrap()
        };
        let (from, to) = if older_asks {
            (ItemId(1), ItemId(2))
        } else {
            (ItemId(2), ItemId(1))
        };
        assert_eq!(
            events,
            [
                EventKind::Linked(Linked {
                    from,
                    to,
                    kind: LinkKind::Same,
                    by: ALICE,
                }),
                EventKind::ItemDropped(ItemDropped {
                    item: ItemId(2),
                    by: ALICE,
                    into: Some(ItemId(1)),
                    reason: None,
                }),
            ],
            "older asks: {older_asks}"
        );
        assert_eq!(
            (b.state().status, b.state().stage),
            (ItemStatus::Dropped, Stage::Closed)
        );
        assert_eq!(
            (a.state().status, a.state().stage),
            (ItemStatus::Open, Stage::Open)
        );
    }
}

fn until(item: u64, reaches: ItemMilestone) -> HoldKind {
    HoldKind::UntilItem(UntilItem {
        item: ItemId(item),
        reaches,
    })
}

#[test]
fn the_holds_waiting_for_an_item_dropped_into_another_wait_for_that_one_unless_already_or_for_itself()
 {
    let staging = || ItemMilestone::Deployed(Environment::parse("staging").unwrap());
    let mut c = item(3, ItemStatus::Open);
    held(
        &mut c,
        10,
        until(2, ItemMilestone::Merged),
        "needs the new rates",
    );
    held(&mut c, 11, until(1, staging()), "on staging first");
    held(&mut c, 12, until(2, staging()), "on staging first");
    held(
        &mut c,
        13,
        HoldKind::NeedsPerson(NeedsPerson {}),
        "legal signs off",
    );
    held(
        &mut c,
        14,
        until(5, ItemMilestone::Merged),
        "after the export",
    );

    let handed = c.hand_holds_over(ItemId(2), ItemId(1), ItemStatus::Open, &[], BOB);

    assert_eq!(
        handed,
        [
            EventKind::HoldSet(HoldSet {
                item: ItemId(3),
                hold: HoldId(10),
                kind: until(1, ItemMilestone::Merged),
                text: HoldText::parse("needs the new rates").unwrap(),
                by: BOB,
            }),
            EventKind::HoldLifted(HoldLifted {
                item: ItemId(3),
                hold: HoldId(12),
                by: None,
                reason: LiftReason::ItemDropped { item: ItemId(2) },
            }),
        ]
    );
    let left: Vec<(HoldId, HoldKind)> = c
        .state()
        .holds
        .iter()
        .map(|hold| (hold.id, hold.kind.clone()))
        .collect();
    assert_eq!(
        left,
        [
            (HoldId(10), until(1, ItemMilestone::Merged)),
            (HoldId(11), until(1, staging())),
            (HoldId(13), HoldKind::NeedsPerson(NeedsPerson {})),
            (HoldId(14), until(5, ItemMilestone::Merged)),
        ]
    );

    let mut a = item(1, ItemStatus::Open);
    held(
        &mut a,
        20,
        until(2, ItemMilestone::Merged),
        "after its duplicate",
    );
    assert_eq!(
        a.hand_holds_over(ItemId(2), ItemId(1), ItemStatus::Open, &[], BOB),
        [EventKind::HoldLifted(HoldLifted {
            item: ItemId(1),
            hold: HoldId(20),
            by: None,
            reason: LiftReason::ItemDropped { item: ItemId(2) },
        })],
        "the item it was dropped into does not wait for itself"
    );
    assert!(a.state().holds.is_empty());
}

#[test]
fn a_hold_handed_to_an_item_that_already_got_where_it_waited_is_lifted_instead() {
    let staging = || ItemMilestone::Deployed(Environment::parse("staging").unwrap());
    let merged = [pr()];
    let rows: [(ItemStatus, &[PrRef], ItemMilestone, bool, &str); 4] = [
        (
            ItemStatus::Done,
            &[],
            ItemMilestone::Merged,
            true,
            "a done item has no merge still to come",
        ),
        (
            ItemStatus::Done,
            &[],
            staging(),
            false,
            "a done item can still be deployed",
        ),
        (
            ItemStatus::Dropped,
            &[],
            staging(),
            true,
            "a dropped item gets no further",
        ),
        (
            ItemStatus::Open,
            &merged,
            ItemMilestone::Merged,
            true,
            "an open item whose pull request was merged",
        ),
    ];
    for (status, prs, reaches, lifted, case) in rows {
        let mut c = item(3, ItemStatus::Open);
        held(&mut c, 10, until(2, reaches.clone()), "needs the new rates");

        let handed = c.hand_holds_over(ItemId(2), ItemId(1), status, prs, BOB);

        let left: Vec<(HoldId, HoldKind)> = c
            .state()
            .holds
            .iter()
            .map(|hold| (hold.id, hold.kind.clone()))
            .collect();
        if lifted {
            assert_eq!(
                handed,
                [EventKind::HoldLifted(HoldLifted {
                    item: ItemId(3),
                    hold: HoldId(10),
                    by: None,
                    reason: LiftReason::ItemDropped { item: ItemId(2) },
                })],
                "{case}"
            );
            assert!(left.is_empty(), "{case}");
        } else {
            assert_eq!(
                handed,
                [EventKind::HoldSet(HoldSet {
                    item: ItemId(3),
                    hold: HoldId(10),
                    kind: until(1, reaches.clone()),
                    text: HoldText::parse("needs the new rates").unwrap(),
                    by: BOB,
                })],
                "{case}"
            );
            assert_eq!(left, [(HoldId(10), until(1, reaches))], "{case}");
        }
    }
}

#[test]
fn of_two_items_made_at_the_same_moment_the_higher_id_is_the_newer() {
    let mut a = item(1, ItemStatus::Open);
    let mut b_state = item(2, ItemStatus::Open).into_state();
    b_state.created_at = a.state().created_at;
    let mut b = Item::restore(b_state).unwrap();
    a.link(&mut b, LinkKind::Same, ALICE, at(5)).unwrap();
    assert_eq!(b.state().status, ItemStatus::Dropped);
    let mut c_state = item(3, ItemStatus::Open).into_state();
    c_state.created_at = at(0);
    let mut c = Item::restore(c_state).unwrap();
    let mut d = item(4, ItemStatus::Open);
    d.link(&mut c, LinkKind::Same, ALICE, at(5)).unwrap();
    assert_eq!(
        (c.state().status, d.state().status),
        (ItemStatus::Open, ItemStatus::Dropped),
        "the later creation is the newer, whatever its id"
    );
}

#[test]
fn a_same_link_is_refused_while_the_newer_item_is_claimed_and_nothing_changes() {
    let mut a = item(1, ItemStatus::Open);
    let mut b = item(2, ItemStatus::Claimed);
    let (a_before, b_before) = (a.clone(), b.clone());
    let error = a.link(&mut b, LinkKind::Same, ALICE, at(5)).unwrap_err();
    assert_eq!(error.code(), "claimed_item_cannot_be_dropped");
    assert_eq!((a, b), (a_before, b_before));
}

#[test]
fn a_same_link_to_a_newer_item_already_closed_records_the_link_and_leaves_it_closed() {
    let mut a = item(1, ItemStatus::Open);
    let mut b = item(2, ItemStatus::Done);
    let events = a.link(&mut b, LinkKind::Same, ALICE, at(5)).unwrap();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(b.state().status, ItemStatus::Done);
}

#[test]
fn other_links_change_neither_item_and_no_item_links_to_itself() {
    let mut a = item(1, ItemStatus::Open);
    let mut b = item(2, ItemStatus::Open);
    let events = b.link(&mut a, LinkKind::FollowUp, ALICE, at(5)).unwrap();
    assert_eq!(
        events,
        [EventKind::Linked(Linked {
            from: ItemId(2),
            to: ItemId(1),
            kind: LinkKind::FollowUp,
            by: ALICE,
        })]
    );
    assert_eq!(b.state().status, ItemStatus::Open);
    let mut again = item(2, ItemStatus::Open);
    assert_eq!(
        b.link(&mut again, LinkKind::Twin, ALICE, at(6))
            .unwrap_err()
            .code(),
        "link_to_itself"
    );
}

#[test]
fn a_pair_answered_differs_is_answered_both_ways_and_other_kinds_one_way() {
    let link = |kind| Link {
        from: ItemId(2),
        to: ItemId(1),
        kind,
        by: ALICE,
        at: at(1),
    };
    let differs = link(LinkKind::Differs);
    assert!(differs.answers(ItemId(2), ItemId(1)));
    assert!(differs.answers(ItemId(1), ItemId(2)));
    assert!(!differs.answers(ItemId(1), ItemId(3)));
    let follow_up = link(LinkKind::FollowUp);
    assert!(follow_up.answers(ItemId(2), ItemId(1)));
    assert!(!follow_up.answers(ItemId(1), ItemId(2)));
}

#[test]
fn a_member_drops_an_open_item_with_a_reason_and_no_claimed_or_closed_one() {
    let mut open = item(1, ItemStatus::Open);
    let why = DropReason::parse("the customer left").unwrap();
    let events = open.drop_item(why.clone(), ALICE, at(1)).unwrap();
    assert_eq!(
        events,
        [EventKind::ItemDropped(ItemDropped {
            item: ItemId(1),
            by: ALICE,
            into: None,
            reason: Some(why.clone()),
        })]
    );
    assert_eq!(
        (open.state().status, open.state().stage),
        (ItemStatus::Dropped, Stage::Closed)
    );
    for (status, code) in [
        (ItemStatus::Claimed, "claimed_item_cannot_be_dropped"),
        (ItemStatus::Done, "item_not_open"),
        (ItemStatus::Dropped, "item_not_open"),
    ] {
        let mut shut = item(1, status);
        assert_eq!(
            shut.drop_item(why.clone(), ALICE, at(1))
                .unwrap_err()
                .code(),
            code,
            "{status:?}"
        );
        assert_eq!(shut.state().status, status);
    }
}

#[test]
fn a_member_moves_a_claimed_items_stage_to_ready_for_qa_and_back_to_claimed() {
    let mut in_review = item_at(1, ItemStatus::Claimed, Stage::InReview);
    let events = in_review
        .set_stage(
            Stage::ReadyForQa,
            None,
            BOB,
            reason("verified on staging"),
            at(1),
        )
        .unwrap();
    assert_eq!(
        events,
        [EventKind::StageChanged(StageChanged {
            item: ItemId(1),
            by: BOB,
            reason: reason("verified on staging"),
            from: Stage::InReview,
            to: Stage::ReadyForQa,
            from_tracker: false,
        })]
    );
    assert_eq!(in_review.state().stage, Stage::ReadyForQa);
    assert_eq!(in_review.state().status, ItemStatus::Claimed);
    in_review
        .set_stage(Stage::Claimed, None, BOB, reason("failed QA"), at(2))
        .unwrap();
    assert_eq!(in_review.state().stage, Stage::Claimed);
    assert!(
        in_review
            .set_stage(Stage::Claimed, None, BOB, reason("again"), at(3))
            .unwrap()
            .is_empty(),
        "moving to the stage it is at changes nothing"
    );
}

#[test]
fn a_stage_move_to_open_in_review_or_closed_or_on_an_unclaimed_item_is_refused() {
    let rows = [
        (ItemStatus::Claimed, Stage::Open),
        (ItemStatus::Claimed, Stage::InReview),
        (ItemStatus::Claimed, Stage::Closed),
        (ItemStatus::Open, Stage::ReadyForQa),
        (ItemStatus::Done, Stage::Claimed),
    ];
    for (status, target) in rows {
        let mut subject = item(1, status);
        let before = subject.clone();
        let error = subject
            .set_stage(target, None, BOB, reason("try"), at(1))
            .unwrap_err();
        assert_eq!(
            error.code(),
            "invalid_stage_move",
            "{status:?} to {target:?}"
        );
        assert!(matches!(error, ItemError::InvalidStageMove { .. }));
        assert_eq!(subject, before);
    }
}

#[test]
fn a_guarded_stage_move_outside_its_stages_does_nothing_and_refuses_nothing() {
    let guard = [Stage::Claimed, Stage::InReview];
    let mut in_qa = item_at(1, ItemStatus::Claimed, Stage::ReadyForQa);
    assert!(
        in_qa
            .set_stage(Stage::ReadyForQa, Some(&guard), BOB, reason("qa"), at(1))
            .unwrap()
            .is_empty()
    );
    let mut done = item(2, ItemStatus::Done);
    assert!(
        done.set_stage(Stage::ReadyForQa, Some(&guard), BOB, reason("qa"), at(1))
            .unwrap()
            .is_empty()
    );
    let mut in_review = item_at(3, ItemStatus::Claimed, Stage::InReview);
    let moved = in_review
        .set_stage(Stage::ReadyForQa, Some(&guard), BOB, reason("qa"), at(1))
        .unwrap();
    assert_eq!(moved.len(), 1);
    assert_eq!(in_review.state().stage, Stage::ReadyForQa);
}

#[test]
fn a_stage_taken_from_the_board_is_nobodys_act_and_never_brings_an_item_back() {
    let mut in_review = item_at(1, ItemStatus::Claimed, Stage::InReview);
    let taken = in_review
        .adopt_stage(Stage::ReadyForQa, BOB, reason("on the board"), at(1))
        .unwrap();
    let [moved] = taken.as_slice() else {
        panic!("one move: {taken:?}");
    };
    assert_eq!(moved.done_by(), None);
    assert_eq!(in_review.state().stage, Stage::ReadyForQa);
    let again = in_review.adopt_stage(Stage::Claimed, BOB, reason("on the board"), at(2));
    assert_eq!(again.unwrap(), []);
    assert_eq!(in_review.state().stage, Stage::ReadyForQa);
}

#[test]
fn evidence_is_taken_on_a_claimed_or_done_item_once_for_the_same_digest() {
    let digest = |digit: &str| EvidenceDigest::parse(&digit.repeat(64)).unwrap();
    for status in [ItemStatus::Claimed, ItemStatus::Done] {
        let mut subject = item(1, status);
        let text =
            Evidence::parse("Checked the totals on staging: 10.005 rounds to 10.01.").unwrap();
        let events = subject
            .add_evidence(&text, digest("a"), BOB, at(1))
            .unwrap();
        assert_eq!(
            events,
            [EventKind::EvidenceGiven(EvidenceGiven {
                item: ItemId(1),
                by: BOB,
                digest: digest("a"),
                run_checks: false,
            })],
            "{status:?}"
        );
        assert!(
            subject
                .add_evidence(&text, digest("a"), ALICE, at(2))
                .unwrap()
                .is_empty()
        );
        let other = Evidence::parse("Checked again in production.").unwrap();
        let again = subject
            .add_evidence(&other, digest("b"), BOB, at(3))
            .unwrap();
        assert_eq!(again.len(), 1);
    }
    for status in [ItemStatus::Open, ItemStatus::Dropped] {
        let mut subject = item(1, status);
        let text = Evidence::parse("Checked.").unwrap();
        assert_eq!(
            subject
                .add_evidence(&text, digest("c"), BOB, at(1))
                .unwrap_err()
                .code(),
            "evidence_not_accepted",
            "{status:?}"
        );
    }
}
