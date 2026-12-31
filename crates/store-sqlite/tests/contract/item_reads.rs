//! The contract of what is read of work items beside their aggregate: the items in queue order
//! after a position and filtered by what they hold, an item's import key, the reference it is
//! given later, the evidence given on it, every hold of a project, and what is computed about an
//! item from what was reported of it.

use super::*;

use yw_app::item_facts::{PrState, ReportedPr};
use yw_app::records::{GivenEvidence, PublishedFilter, QueueFilter, QueuePosition, SourceKey};
use yw_domain::colour::Colour;
use yw_domain::event::{Linked, PrMerged, PrReported, Renewed, ReviewStarted};
use yw_domain::ids::HoldId;
use yw_domain::item::{
    Evidence, EvidenceDigest, Hold, HoldKind, HoldText, ItemState, LinkKind, Listed, NeedsPerson,
    Severity, Stage,
};
use yw_domain::label::{Label, LabelFilter, LabelName};

contract!(
    items_are_read_in_queue_order_after_a_position_and_by_what_they_hold,
    an_import_key_finds_its_item_and_is_held_once_in_a_project,
    a_reference_given_to_an_item_finds_it_and_is_held_once_in_a_project,
    evidence_is_kept_once_per_item_and_digest_and_read_in_the_order_given,
    every_hold_of_a_project_is_read_with_its_item,
    an_items_computed_links_are_the_pull_requests_reported_for_it_and_its_footprints,
    an_item_last_changed_when_the_newest_event_kept_for_good_that_names_it_happened,
);

async fn state(store: &Arc<dyn Store>, project: ProjectId, id: ItemId) -> ItemState {
    let mut tx = store.begin().await.unwrap();
    tx.item_state(project, id).await.unwrap().unwrap()
}

async fn save(store: &Arc<dyn Store>, project: ProjectId, item: &ItemState) {
    let mut tx = store.begin().await.unwrap();
    tx.save_item_state(project, item).await.unwrap();
    tx.commit().await.unwrap();
}

fn needs_person(id: u64, set: i64) -> Hold {
    Hold {
        id: HoldId(id),
        kind: HoldKind::NeedsPerson(NeedsPerson {}),
        text: HoldText::parse("the customer decides").unwrap(),
        set_by: ALICE,
        set_at: at(set),
    }
}

fn published(published: bool, prefixes: &[&str]) -> PublishedFilter {
    PublishedFilter {
        published,
        prefixes: prefixes.iter().map(|prefix| (*prefix).to_owned()).collect(),
    }
}

fn labels(names: &[&str]) -> BTreeSet<LabelName> {
    let names = names.iter().map(|name| LabelName::parse(name).unwrap());
    names.collect()
}

fn labelled_with(any: &[&str], none: bool) -> QueueFilter {
    let any = labels(any);
    QueueFilter {
        labels: Some(LabelFilter { any, none }),
        ..QueueFilter::default()
    }
}

fn position(item: &ItemState) -> QueuePosition {
    QueuePosition {
        rank: item.rank.clone(),
        id: item.id,
    }
}

async fn items_are_read_in_queue_order_after_a_position_and_by_what_they_hold(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for name in labels(&["bug", "ui"]) {
        let colour = Colour::Gray;
        tx.put_label(A, &Label { name, colour }).await.unwrap();
    }
    tx.commit().await.unwrap();
    let first = ItemState {
        stage: Stage::Open,
        labels: labels(&["bug"]),
        module: Some(Listed::restore("billing").unwrap()),
        severity: Some(Severity::S2),
        ..state(&store, A, FIRST).await
    };
    save(&store, A, &first).await;
    let second = ItemState {
        status: ItemStatus::Claimed,
        stage: Stage::InReview,
        module: Some(Listed::restore("search").unwrap()),
        labels: labels(&["bug", "ui"]),
        ..state(&store, A, SECOND).await
    };
    save(&store, A, &second).await;
    let third = ItemState {
        status: ItemStatus::Dropped,
        stage: Stage::Closed,
        parent: Some(FIRST),
        holds: vec![needs_person(71, 20)],
        ..state(&store, A, THIRD).await
    };
    save(&store, A, &third).await;
    let mut tx = store.begin().await.unwrap();
    tx.save_claim(A, &claim(SECOND, BOB, BOB_LAPTOP, &[]))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let read = |filter: QueueFilter, after: Option<QueuePosition>, limit: usize| {
        let store = store.clone();
        async move {
            let mut tx = store.begin().await.unwrap();
            tx.items_in_queue(A, &filter, after.as_ref(), limit)
                .await
                .unwrap()
        }
    };
    let ids = |states: &[ItemState]| states.iter().map(|s| s.id).collect::<Vec<_>>();
    let all = read(QueueFilter::default(), None, 10).await;
    assert_eq!(all, [first.clone(), second.clone(), third.clone()]);
    let cases: Vec<(&str, QueueFilter, Vec<ItemId>)> = vec![
        (
            "several stages",
            QueueFilter {
                stages: BTreeSet::from([Stage::Open, Stage::InReview]),
                ..QueueFilter::default()
            },
            vec![FIRST, SECOND],
        ),
        (
            "one stage",
            QueueFilter {
                stages: BTreeSet::from([Stage::Closed]),
                ..QueueFilter::default()
            },
            vec![THIRD],
        ),
        (
            "module",
            QueueFilter {
                module: Some(Listed::restore("search").unwrap()),
                ..QueueFilter::default()
            },
            vec![SECOND],
        ),
        (
            "severity",
            QueueFilter {
                severity: Some(Severity::S2),
                ..QueueFilter::default()
            },
            vec![FIRST],
        ),
        (
            "holder",
            QueueFilter {
                holder: Some(BOB),
                ..QueueFilter::default()
            },
            vec![SECOND],
        ),
        (
            "held",
            QueueFilter {
                held: Some(true),
                ..QueueFilter::default()
            },
            vec![THIRD],
        ),
        (
            "not held",
            QueueFilter {
                held: Some(false),
                ..QueueFilter::default()
            },
            vec![FIRST, SECOND],
        ),
        (
            "published under one of the prefixes",
            QueueFilter {
                published: Some(published(true, &["gh:acme/widgets#", "gh:acme/gadgets#"])),
                ..QueueFilter::default()
            },
            vec![FIRST, THIRD],
        ),
        (
            "not published under any of the prefixes, or with no reference",
            QueueFilter {
                published: Some(published(false, &["gh:acme/widgets#"])),
                ..QueueFilter::default()
            },
            vec![SECOND],
        ),
        (
            "a prefix is matched as it is written, never as a pattern",
            QueueFilter {
                published: Some(published(true, &["gh:acme/wid_ets#", "gh:acme/%"])),
                ..QueueFilter::default()
            },
            vec![],
        ),
        (
            "with no prefix nothing is published",
            QueueFilter {
                published: Some(published(false, &[])),
                ..QueueFilter::default()
            },
            vec![FIRST, SECOND, THIRD],
        ),
        (
            "one of the labels",
            labelled_with(&["bug", "ui"], false),
            vec![FIRST, SECOND],
        ),
        (
            "one label, or none at all",
            labelled_with(&["ui"], true),
            vec![SECOND, THIRD],
        ),
        ("no label", labelled_with(&[], true), vec![THIRD]),
        (
            "a label no item has",
            labelled_with(&["docs"], false),
            vec![],
        ),
        (
            "part of one",
            QueueFilter {
                parent: Some(FIRST),
                ..QueueFilter::default()
            },
            vec![THIRD],
        ),
    ];
    for (case, filter, expected) in cases {
        assert_eq!(ids(&read(filter, None, 10).await), expected, "{case}");
    }
    assert_eq!(
        ids(&read(QueueFilter::default(), Some(position(&first)), 1).await),
        [SECOND],
        "after a position, up to the limit"
    );
    let shares_first = ItemState {
        rank: first.rank.clone(),
        ..third.clone()
    };
    save(&store, A, &shares_first).await;
    assert_eq!(
        ids(&read(QueueFilter::default(), Some(position(&first)), 10).await),
        [THIRD, SECOND],
        "an item sharing the position's rank comes after it by id"
    );
    let mut tx = store.begin().await.unwrap();
    let gadgets = tx
        .items_in_queue(B, &QueueFilter::default(), None, 10)
        .await
        .unwrap();
    assert_eq!(ids(&gadgets), [GADGET]);
}

async fn an_import_key_finds_its_item_and_is_held_once_in_a_project(store: Arc<dyn Store>) {
    seed(&store).await;
    let key = SourceKey::parse("row-17").unwrap();
    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.item_by_import_key(A, &key).await.unwrap(), None);
    tx.set_item_import_key(A, FIRST, &key).await.unwrap();
    tx.set_item_import_key(B, GADGET, &key).await.unwrap();
    assert_eq!(tx.item_by_import_key(A, &key).await.unwrap(), Some(FIRST));
    assert_eq!(tx.item_by_import_key(B, &key).await.unwrap(), Some(GADGET));
    assert!(is_duplicate(tx.set_item_import_key(A, SECOND, &key).await));
    assert_eq!(tx.item_by_import_key(A, &key).await.unwrap(), Some(FIRST));
}

async fn a_reference_given_to_an_item_finds_it_and_is_held_once_in_a_project(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let reference = ExternalRef::parse("gh:acme/widgets#41").unwrap();
    let mut tx = store.begin().await.unwrap();
    tx.set_item_ref(A, SECOND, &reference).await.unwrap();
    let found = tx.item_by_ref(A, &reference).await.unwrap().unwrap();
    assert_eq!(found.id, SECOND);
    assert_eq!(found.external_ref, Some(reference.clone()));
    assert_eq!(
        tx.item_by_ref(B, &reference).await.unwrap(),
        None,
        "another project's items are not given it"
    );
    let taken = ExternalRef::parse("gh:acme/widgets#3").unwrap();
    assert!(is_duplicate(tx.set_item_ref(A, SECOND, &taken).await));
    assert_eq!(
        tx.item_by_ref(A, &taken).await.unwrap().map(|item| item.id),
        Some(THIRD)
    );
}

fn evidence(item: ItemId, by: MemberId, given: i64, text: &str, digit: char) -> GivenEvidence {
    GivenEvidence {
        item,
        by,
        at: at(given),
        text: Evidence::parse(text).unwrap(),
        digest: EvidenceDigest::parse(&digit.to_string().repeat(64)).unwrap(),
    }
}

async fn evidence_is_kept_once_per_item_and_digest_and_read_in_the_order_given(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let later = evidence(FIRST, BOB, 30, "Checked on production.", 'b');
    let earlier = evidence(FIRST, ALICE, 20, "Checked on staging.", 'a');
    let elsewhere = evidence(SECOND, ALICE, 10, "Checked on staging.", 'a');
    let mut tx = store.begin().await.unwrap();
    tx.insert_evidence(A, &later).await.unwrap();
    tx.insert_evidence(A, &earlier).await.unwrap();
    tx.insert_evidence(A, &elsewhere).await.unwrap();
    assert!(is_duplicate(
        tx.insert_evidence(A, &evidence(FIRST, BOB, 40, "Again.", 'a'))
            .await
    ));
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.evidence_given(A, FIRST).await.unwrap(),
        [earlier.clone(), later.clone()]
    );
    assert_eq!(
        tx.item_state(A, FIRST).await.unwrap().unwrap().evidence,
        BTreeSet::from([earlier.digest, later.digest]),
        "the item's state knows the evidence by its digests"
    );
    assert_eq!(tx.evidence_given(A, THIRD).await.unwrap(), []);
}

async fn every_hold_of_a_project_is_read_with_its_item(store: Arc<dyn Store>) {
    seed(&store).await;
    let third = vec![needs_person(73, 30), needs_person(72, 31)];
    let first = vec![needs_person(71, 40)];
    let gadget = vec![Hold {
        set_by: DAVE,
        ..needs_person(74, 10)
    }];
    for (project, id, holds) in [
        (A, THIRD, third.clone()),
        (A, FIRST, first.clone()),
        (B, GADGET, gadget),
    ] {
        let item = ItemState {
            holds,
            ..state(&store, project, id).await
        };
        save(&store, project, &item).await;
    }

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.all_holds(A).await.unwrap(),
        [
            (FIRST, first[0].clone()),
            (THIRD, third[0].clone()),
            (THIRD, third[1].clone()),
        ],
        "by item, each item's holds in the order they were set"
    );
}

async fn an_items_computed_links_are_the_pull_requests_reported_for_it_and_its_footprints(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let pr = |text: &str| PrRef::parse(text).unwrap();
    let mut tx = store.begin().await.unwrap();
    for kind in [
        EventKind::ReviewStarted(ReviewStarted {
            item: FIRST,
            member: BOB,
            prs: BTreeSet::from([pr("acme/widgets#7"), pr("acme/widgets#8")]),
        }),
        EventKind::ReviewStarted(ReviewStarted {
            item: SECOND,
            member: BOB,
            prs: BTreeSet::from([pr("acme/widgets#9")]),
        }),
        EventKind::PrMerged(PrMerged {
            item: FIRST,
            member: BOB,
            pr: pr("acme/widgets#7"),
            delivered: Some(true),
        }),
        EventKind::ReviewStarted(ReviewStarted {
            item: SECOND,
            member: BOB,
            prs: BTreeSet::from([pr("acme/widgets#9"), pr("acme/widgets#10")]),
        }),
        EventKind::PrDropped(PrReported {
            item: SECOND,
            member: BOB,
            pr: pr("acme/widgets#10"),
        }),
    ] {
        tx.append_event(A, at(20), &kind).await.unwrap();
    }
    let api = footprint(FIRST, "api", "abcd", 20);
    tx.save_footprint(A, &api, &BTreeSet::new()).await.unwrap();
    tx.save_footprint(A, &footprint(SECOND, "api", "abcd", 21), &BTreeSet::new())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let of_first = [
        ReportedPr::new(pr("acme/widgets#7"), PrState::Merged),
        ReportedPr::new(pr("acme/widgets#8"), PrState::Open),
    ];
    let of_second = [ReportedPr::new(pr("acme/widgets#9"), PrState::Open)];
    let asked = BTreeSet::from([FIRST, SECOND, THIRD]);
    assert_eq!(
        tx.pull_requests_of(A, &asked).await.unwrap(),
        BTreeMap::from([(FIRST, of_first.to_vec()), (SECOND, of_second.to_vec())]),
        "each item has its own, and one with none is left out"
    );
    assert_eq!(
        tx.pull_requests_of(B, &asked).await.unwrap(),
        BTreeMap::new()
    );
    for (project, asked, is_one) in [
        (A, "acme/widgets#7", true),
        (A, "acme/widgets#9", true),
        (A, "acme/widgets#1", false),
        (A, "acme/widgets#10", false),
        (B, "acme/widgets#7", false),
    ] {
        let found = tx.is_an_items_pull(project, &pr(asked)).await.unwrap();
        assert_eq!(found, is_one, "{asked} in {project:?}");
    }
    let links = tx.computed_links(A, FIRST).await.unwrap();
    assert_eq!(links.pull_requests, of_first);
    assert_eq!(links.footprints, [api]);
    let none = tx.computed_links(A, THIRD).await.unwrap();
    assert!(none.pull_requests.is_empty() && none.footprints.is_empty());
}

async fn an_item_last_changed_when_the_newest_event_kept_for_good_that_names_it_happened(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let linked = |from, to| {
        EventKind::Linked(Linked {
            from,
            to,
            kind: LinkKind::Sibling,
            by: ALICE,
        })
    };
    let renewed = |item| {
        EventKind::Renewed(Renewed {
            item,
            member: ALICE,
            session: ALICE_LAPTOP,
            host: HostName::parse("laptop").unwrap(),
            areas: BTreeSet::new(),
        })
    };
    let asked = BTreeSet::from([FIRST, SECOND, THIRD]);
    let mut tx = store.begin().await.unwrap();
    for (project, when, kind, expected) in [
        (A, 20, renewed(THIRD), vec![]),
        (
            A,
            21,
            linked(FIRST, SECOND),
            vec![(FIRST, 21), (SECOND, 21)],
        ),
        (
            A,
            22,
            linked(SECOND, GADGET),
            vec![(FIRST, 21), (SECOND, 22)],
        ),
        (A, 23, renewed(SECOND), vec![(FIRST, 21), (SECOND, 22)]),
        (B, 24, linked(FIRST, THIRD), vec![(FIRST, 21), (SECOND, 22)]),
    ] {
        tx.append_event(project, at(when), &kind).await.unwrap();
        let expected: BTreeMap<_, _> =
            (expected.into_iter().map(|(item, when)| (item, at(when)))).collect();
        assert_eq!(
            tx.last_changes_of(A, &asked).await.unwrap(),
            expected,
            "after {} at {when} in {project:?}",
            kind.name()
        );
    }
}
