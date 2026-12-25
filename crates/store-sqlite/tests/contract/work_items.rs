//! The contract of work items as their aggregate holds them: their whole state, their place in the
//! queue, their holds, notes and links, and the history read by the items each event names, run
//! against both stores like every other case of the contract.

use super::*;

use yw_app::item_facts::{PrState, ReportedPr};
use yw_app::records::{QueuedItem, SourceKey};
use yw_domain::event::{Linked, PrReported, Renewed, ReviewStarted};
use yw_domain::ids::{HoldId, NoteId};
use yw_domain::item::{
    Environment, Hold, HoldKind, HoldText, ItemMilestone, ItemState, Link, LinkKind, Listed,
    NeedsPerson, Note, NoteText, Rank, Severity, Stage, Subtask, Summary, UntilCommit, UntilItem,
};

contract!(
    an_items_whole_state_is_saved_and_read_back_and_its_reference_is_left_as_it_was,
    the_queue_is_read_by_rank_then_id_and_a_new_item_goes_last,
    the_items_that_are_part_of_another_are_read_in_queue_order_with_their_own_state,
    holds_go_with_the_items_state_and_are_found_by_the_item_they_wait_for,
    a_hold_key_finds_its_hold_and_is_held_once_in_a_project,
    notes_are_read_newest_first_and_a_note_key_is_held_once_in_a_project,
    a_pair_is_linked_once_per_kind_and_a_differs_link_once_either_way_round,
    deleting_a_link_leaves_the_other_kinds_the_other_way_round_and_other_projects,
    an_items_history_is_read_newest_first_from_the_events_that_name_it,
    the_retention_keeps_the_events_of_items_and_claims_and_remembers_the_newest_it_removed,
);

fn hold(id: u64, kind: HoldKind, set: i64) -> Hold {
    Hold {
        id: HoldId(id),
        kind,
        text: HoldText::parse("Waits for the totals fix").unwrap(),
        set_by: ALICE,
        set_at: at(set),
    }
}

fn until_item(item: ItemId, reaches: ItemMilestone) -> HoldKind {
    HoldKind::UntilItem(UntilItem { item, reaches })
}

fn needs_person() -> HoldKind {
    HoldKind::NeedsPerson(NeedsPerson {})
}

fn production() -> Environment {
    Environment::parse("production").unwrap()
}

fn key(text: &str) -> SourceKey {
    SourceKey::parse(text).unwrap()
}

fn note(id: u64, item: ItemId, by: MemberId, written: i64, publish: bool) -> Note {
    Note {
        id: NoteId(id),
        item,
        text: NoteText::parse("Totals are off by a cent.").unwrap(),
        by,
        at: at(written),
        publish,
        tracker_author: None,
    }
}

fn link(from: ItemId, to: ItemId, kind: LinkKind, linked: i64) -> Link {
    Link {
        from,
        to,
        kind,
        by: ALICE,
        at: at(linked),
    }
}

/// The item's state, read in a transaction of its own.
async fn state(store: &Arc<dyn Store>, project: ProjectId, id: ItemId) -> ItemState {
    let mut tx = store.begin().await.unwrap();
    tx.item_state(project, id).await.unwrap().unwrap()
}

/// Saves the item with these holds and nothing else changed.
async fn hold_with(store: &Arc<dyn Store>, project: ProjectId, id: ItemId, holds: Vec<Hold>) {
    let mut item = state(store, project, id).await;
    item.holds = holds;
    let mut tx = store.begin().await.unwrap();
    tx.save_item_state(project, &item).await.unwrap();
    tx.commit().await.unwrap();
}

async fn an_items_whole_state_is_saved_and_read_back_and_its_reference_is_left_as_it_was(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let fresh = state(&store, A, FIRST).await;
    assert_eq!(fresh.stage, Stage::Open, "an open item starts open");
    assert!(fresh.holds.is_empty() && fresh.summary.is_none() && fresh.severity.is_none());
    assert_eq!(fresh.parent, None);

    let saved = ItemState {
        title: Title::parse("Totals round down").unwrap(),
        priority: Priority::new(0).unwrap(),
        areas_hint: areas(&["api:billing"]),
        status: ItemStatus::Claimed,
        stage: Stage::InReview,
        severity: Some(Severity::S2),
        module: Some(Listed::restore("billing").unwrap()),
        environment: Some(Listed::restore("production").unwrap()),
        work_type: Some(Listed::restore("bug").unwrap()),
        summary: Summary::parse("Totals are off by a cent.").unwrap(),
        parent: Some(SECOND),
        rank: Rank::between(None, Some(&fresh.rank)).unwrap(),
        holds: vec![hold(71, needs_person(), 20)],
        ..fresh.clone()
    };
    let sent = ItemState {
        external_ref: None,
        created_at: at(99),
        ..saved.clone()
    };
    let mut tx = store.begin().await.unwrap();
    tx.save_item_state(A, &sent).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.item_state(A, FIRST).await.unwrap(), Some(saved));
    assert_eq!(
        tx.item_stage(A, FIRST).await.unwrap(),
        Some(Stage::InReview)
    );
    tx.set_item_stage(A, FIRST, Stage::ReadyForQa)
        .await
        .unwrap();
    assert_eq!(
        tx.item_stage(A, FIRST).await.unwrap(),
        Some(Stage::ReadyForQa)
    );
    assert_eq!(tx.item_state(A, GADGET).await.unwrap(), None);
    assert_eq!(tx.item_stage(A, GADGET).await.unwrap(), None);
}

async fn the_queue_is_read_by_rank_then_id_and_a_new_item_goes_last(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let queue = tx.queue(A).await.unwrap();
    let ids: Vec<ItemId> = queue.iter().map(|queued| queued.id).collect();
    assert_eq!(ids, [FIRST, SECOND, THIRD], "items go last as they come");
    assert_eq!(
        queue[0],
        QueuedItem {
            id: FIRST,
            rank: queue[0].rank.clone(),
            priority: Priority::new(2).unwrap(),
            status: ItemStatus::Open,
        }
    );
    let mut third = tx.item_state(A, THIRD).await.unwrap().unwrap();
    third.rank = queue[0].rank.clone();
    tx.save_item_state(A, &third).await.unwrap();
    tx.insert_item(A, &item(ItemId(54), None, BOB))
        .await
        .unwrap();

    let ids: Vec<ItemId> = tx.queue(A).await.unwrap().iter().map(|q| q.id).collect();
    assert_eq!(
        ids,
        [FIRST, THIRD, SECOND, ItemId(54)],
        "a rank shared with another item is ordered by id"
    );
    let ids: Vec<ItemId> = tx.queue(B).await.unwrap().iter().map(|q| q.id).collect();
    assert_eq!(ids, [GADGET]);
}

async fn the_items_that_are_part_of_another_are_read_in_queue_order_with_their_own_state(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let fourth = ItemId(54);
    let mut tx = store.begin().await.unwrap();
    let closed = ItemRecord {
        closed: true,
        ..item(fourth, None, BOB)
    };
    tx.insert_item(A, &closed).await.unwrap();
    let first = tx.item_state(A, FIRST).await.unwrap().unwrap();
    let before_all = Rank::between(None, Some(&first.rank)).unwrap();
    for (id, parent, rank) in [
        (SECOND, FIRST, None),
        (THIRD, SECOND, Some(before_all)),
        (fourth, FIRST, None),
    ] {
        let mut part = tx.item_state(A, id).await.unwrap().unwrap();
        part.parent = Some(parent);
        part.rank = rank.unwrap_or(part.rank);
        tx.save_item_state(A, &part).await.unwrap();
    }
    let above = ItemId(62);
    tx.insert_item(B, &item(above, None, DAVE)).await.unwrap();
    let mut elsewhere = tx.item_state(B, GADGET).await.unwrap().unwrap();
    elsewhere.parent = Some(above);
    tx.save_item_state(B, &elsewhere).await.unwrap();
    let mut dropped = tx.item_state(A, THIRD).await.unwrap().unwrap();
    (dropped.status, dropped.stage) = (ItemStatus::Dropped, Stage::Closed);
    tx.save_item_state(A, &dropped).await.unwrap();
    tx.commit().await.unwrap();

    let part = |item, parent, status, closed| Subtask {
        item,
        parent,
        status,
        closed,
    };
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.subtasks(A).await.unwrap(),
        [
            part(THIRD, SECOND, ItemStatus::Dropped, false),
            part(SECOND, FIRST, ItemStatus::Open, false),
            part(fourth, FIRST, ItemStatus::Open, true),
        ]
    );
}

async fn holds_go_with_the_items_state_and_are_found_by_the_item_they_wait_for(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let merged = hold(71, until_item(THIRD, ItemMilestone::Merged), 20);
    let person = hold(72, needs_person(), 21);
    let deployed = hold(
        73,
        until_item(THIRD, ItemMilestone::Deployed(production())),
        22,
    );
    let commit = hold(
        74,
        HoldKind::UntilCommit(UntilCommit {
            repo: RepoId::parse("api").unwrap(),
            commit: yw_domain::commit::CommitSha::parse("abc1234").unwrap(),
            environment: production(),
        }),
        23,
    );
    hold_with(&store, A, FIRST, vec![merged.clone(), person.clone()]).await;
    hold_with(&store, A, SECOND, vec![deployed.clone()]).await;
    hold_with(&store, A, THIRD, vec![commit.clone()]).await;

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.item_state(A, FIRST).await.unwrap().unwrap().holds,
        [merged, person.clone()]
    );
    assert_eq!(
        tx.item_state(A, THIRD).await.unwrap().unwrap().holds,
        [commit]
    );
    assert_eq!(
        tx.items_waiting_for(A, THIRD).await.unwrap(),
        [FIRST, SECOND]
    );
    assert!(tx.items_waiting_for(A, FIRST).await.unwrap().is_empty());
    assert!(tx.items_waiting_for(B, THIRD).await.unwrap().is_empty());
    assert_eq!(tx.held_items(A).await.unwrap(), [FIRST, SECOND, THIRD]);
    assert!(tx.held_items(B).await.unwrap().is_empty());
    drop(tx);

    hold_with(&store, A, FIRST, vec![person.clone()]).await;
    hold_with(&store, A, THIRD, Vec::new()).await;
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.item_state(A, FIRST).await.unwrap().unwrap().holds,
        [person]
    );
    assert_eq!(
        tx.items_waiting_for(A, THIRD).await.unwrap(),
        [SECOND],
        "a hold the item no longer holds is gone"
    );
    assert_eq!(tx.held_items(A).await.unwrap(), [FIRST, SECOND]);
    drop(tx);

    let mut gadget = state(&store, B, GADGET).await;
    gadget.holds = vec![hold(76, needs_person(), 24)];
    let mut tx = store.begin().await.unwrap();
    tx.save_item_state(B, &gadget).await.unwrap();
    assert!(
        tx.commit().await.is_err(),
        "a hold set by someone the project does not have fails the commit"
    );
    assert!(state(&store, B, GADGET).await.holds.is_empty());
}

async fn a_hold_key_finds_its_hold_and_is_held_once_in_a_project(store: Arc<dyn Store>) {
    seed(&store).await;
    let first = hold(71, needs_person(), 20);
    let second = hold(72, needs_person(), 21);
    hold_with(&store, A, FIRST, vec![first.clone(), second.clone()]).await;
    let elsewhere = Hold {
        set_by: DAVE,
        ..hold(75, needs_person(), 22)
    };
    hold_with(&store, B, GADGET, vec![elsewhere]).await;

    let mut tx = store.begin().await.unwrap();
    tx.set_hold_source_key(A, first.id, &key("row-17"))
        .await
        .unwrap();
    assert_eq!(
        tx.hold_by_source_key(A, &key("row-17")).await.unwrap(),
        Some((FIRST, first))
    );
    assert!(is_duplicate(
        tx.set_hold_source_key(A, second.id, &key("row-17")).await
    ));
    tx.set_hold_source_key(B, HoldId(75), &key("row-17"))
        .await
        .unwrap();
    assert_eq!(
        tx.hold_by_source_key(A, &key("row-18")).await.unwrap(),
        None
    );
    tx.commit().await.unwrap();

    hold_with(&store, A, FIRST, vec![second.clone()]).await;
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.hold_by_source_key(A, &key("row-17")).await.unwrap(),
        None,
        "a lifted hold takes its key with it"
    );
    tx.set_hold_source_key(A, second.id, &key("row-17"))
        .await
        .unwrap();
    assert_eq!(
        tx.hold_by_source_key(A, &key("row-17")).await.unwrap(),
        Some((FIRST, second))
    );
}

async fn notes_are_read_newest_first_and_a_note_key_is_held_once_in_a_project(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let oldest = note(81, FIRST, ALICE, 30, true);
    let earlier_id = note(82, FIRST, BOB, 40, false);
    let later_id = note(83, FIRST, ALICE, 40, false);
    let other = note(84, SECOND, BOB, 50, false);
    let mut tx = store.begin().await.unwrap();
    tx.insert_note(A, &oldest, Some(&key("mail-1")))
        .await
        .unwrap();
    for written in [&earlier_id, &later_id, &other] {
        tx.insert_note(A, written, None).await.unwrap();
    }
    assert!(is_duplicate(
        tx.insert_note(A, &note(85, SECOND, BOB, 60, false), Some(&key("mail-1")))
            .await
    ));
    assert!(is_duplicate(tx.insert_note(A, &oldest, None).await));
    tx.insert_note(B, &note(86, GADGET, DAVE, 60, false), Some(&key("mail-1")))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.notes_of(A, FIRST).await.unwrap(),
        [later_id, earlier_id, oldest.clone()],
        "newest first, and of two written at once the later id first"
    );
    assert_eq!(tx.notes_of(A, SECOND).await.unwrap(), [other]);
    assert_eq!(
        tx.note_by_source_key(A, &key("mail-1")).await.unwrap(),
        Some(oldest)
    );
    assert_eq!(
        tx.note_by_source_key(A, &key("mail-2")).await.unwrap(),
        None
    );
}

async fn a_pair_is_linked_once_per_kind_and_a_differs_link_once_either_way_round(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let follow_up = link(FIRST, SECOND, LinkKind::FollowUp, 30);
    let back = link(SECOND, FIRST, LinkKind::FollowUp, 31);
    let differs = link(FIRST, THIRD, LinkKind::Differs, 32);
    let sibling = link(FIRST, SECOND, LinkKind::Sibling, 33);
    let mut tx = store.begin().await.unwrap();
    assert!(tx.insert_link(A, &follow_up).await.unwrap());
    assert!(
        !tx.insert_link(A, &link(FIRST, SECOND, LinkKind::FollowUp, 40))
            .await
            .unwrap(),
        "the same pair and kind is linked once"
    );
    assert!(
        tx.insert_link(A, &back).await.unwrap(),
        "a follow-up the other way round is another link"
    );
    assert!(tx.insert_link(A, &differs).await.unwrap());
    assert!(
        !tx.insert_link(A, &link(THIRD, FIRST, LinkKind::Differs, 41))
            .await
            .unwrap(),
        "a differs link answers the pair both ways"
    );
    assert!(tx.insert_link(A, &sibling).await.unwrap());
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.links_of(A, FIRST).await.unwrap(),
        [follow_up, back, differs.clone(), sibling]
    );
    assert_eq!(tx.links_of(A, THIRD).await.unwrap(), [differs]);
    assert!(tx.links_of(B, FIRST).await.unwrap().is_empty());
}

async fn deleting_a_link_leaves_the_other_kinds_the_other_way_round_and_other_projects(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let gone = link(FIRST, SECOND, LinkKind::FollowUp, 30);
    let back = link(SECOND, FIRST, LinkKind::FollowUp, 31);
    let sibling = link(FIRST, SECOND, LinkKind::Sibling, 32);
    let mut tx = store.begin().await.unwrap();
    for stored in [&gone, &back, &sibling] {
        tx.insert_link(A, stored).await.unwrap();
    }
    tx.delete_link(B, &gone).await.unwrap();
    assert_eq!(tx.links_of(A, FIRST).await.unwrap().len(), 3);
    tx.delete_link(A, &gone).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.links_of(A, FIRST).await.unwrap(), [back, sibling]);
}

async fn an_items_history_is_read_newest_first_from_the_events_that_name_it(store: Arc<dyn Store>) {
    seed(&store).await;
    let created = |item: ItemId| {
        EventKind::ItemCreated(ItemCreated {
            item,
            external_ref: None,
            title: Title::parse("Fix the invoice totals").unwrap(),
            by: ALICE,
            similar_unchecked: None,
            parent: None,
        })
    };
    let mut tx = store.begin().await.unwrap();
    let mut ids = Vec::new();
    for (project, kind) in [
        (A, created(FIRST)),
        (A, EventKind::SettingsChanged(SettingsChanged { by: ALICE })),
        (
            A,
            EventKind::Claimed(Claimed {
                item: FIRST,
                member: ALICE,
                session: ALICE_LAPTOP,
                host: HostName::parse("laptop").unwrap(),
                areas: areas(&["api:billing"]),
            }),
        ),
        (
            A,
            EventKind::Linked(Linked {
                from: FIRST,
                to: SECOND,
                kind: LinkKind::FollowUp,
                by: ALICE,
            }),
        ),
        (B, created(GADGET)),
        (A, created(SECOND)),
    ] {
        ids.push(tx.append_event(project, at(20), &kind).await.unwrap());
    }
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let history = |events: Vec<Event>| -> Vec<EventId> { events.iter().map(|e| e.id).collect() };
    let first = tx.item_events(A, FIRST, None, 10).await.unwrap();
    assert_eq!(history(first.clone()), [ids[3], ids[2], ids[0]]);
    assert_eq!(
        first[2],
        Event {
            id: ids[0],
            project: A,
            at: at(20),
            kind: created(FIRST),
        }
    );
    assert_eq!(
        history(tx.item_events(A, SECOND, None, 10).await.unwrap()),
        [ids[5], ids[3]],
        "an event is in the history of every item it names"
    );
    assert_eq!(
        history(tx.item_events(A, FIRST, Some(ids[3]), 1).await.unwrap()),
        [ids[2]],
        "read on from before an event, a page at a time"
    );
    assert_eq!(
        history(tx.item_events(B, GADGET, None, 10).await.unwrap()),
        [ids[4]]
    );
    assert!(tx.item_events(B, FIRST, None, 10).await.unwrap().is_empty());
}

async fn the_retention_keeps_the_events_of_items_and_claims_and_remembers_the_newest_it_removed(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let pr = PrRef::parse("acme/widgets#7").unwrap();
    let renewed = EventKind::Renewed(Renewed {
        item: FIRST,
        member: ALICE,
        session: ALICE_LAPTOP,
        host: HostName::parse("laptop").unwrap(),
        areas: areas(&["api:billing"]),
    });
    let mut tx = store.begin().await.unwrap();
    let mut ids = Vec::new();
    for (seconds, kind) in [
        (
            10,
            EventKind::ItemCreated(ItemCreated {
                item: FIRST,
                external_ref: None,
                title: Title::parse("Fix the invoice totals").unwrap(),
                by: ALICE,
                similar_unchecked: None,
                parent: None,
            }),
        ),
        (
            15,
            EventKind::SettingsChanged(SettingsChanged { by: ALICE }),
        ),
        (16, renewed),
        (
            20,
            EventKind::Claimed(Claimed {
                item: FIRST,
                member: ALICE,
                session: ALICE_LAPTOP,
                host: HostName::parse("laptop").unwrap(),
                areas: areas(&["api:billing"]),
            }),
        ),
        (
            21,
            EventKind::ReviewStarted(ReviewStarted {
                item: FIRST,
                member: ALICE,
                prs: BTreeSet::from([pr.clone()]),
            }),
        ),
        (
            22,
            EventKind::PrMerged(PrReported {
                item: FIRST,
                member: ALICE,
                pr: pr.clone(),
            }),
        ),
        (
            30,
            EventKind::SettingsChanged(SettingsChanged { by: ALICE }),
        ),
    ] {
        ids.push(tx.append_event(A, at(seconds), &kind).await.unwrap());
    }
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let pruned = tx.delete_events_before(A, at(25)).await.unwrap();
    assert_eq!(
        tx.computed_links(A, FIRST).await.unwrap().pull_requests,
        [ReportedPr::new(pr, PrState::Merged)],
        "a pull request merged before the date still reads merged"
    );
    assert_eq!(
        pruned,
        PrunedEvents {
            count: 2,
            through: Some(ids[2]),
        },
        "the newest removed, not the newest before the date"
    );
    assert_eq!(tx.events_pruned_through(A).await.unwrap(), Some(ids[2]));
    let left: Vec<EventId> = tx
        .events_after(A, None, 10)
        .await
        .unwrap()
        .iter()
        .map(|event| event.id)
        .collect();
    assert_eq!(left, [ids[0], ids[3], ids[4], ids[5], ids[6]]);
    let history: Vec<EventId> = tx
        .item_events(A, FIRST, None, 10)
        .await
        .unwrap()
        .iter()
        .map(|event| event.id)
        .collect();
    assert_eq!(history, [ids[5], ids[4], ids[3], ids[0]]);
    assert_eq!(
        tx.delete_events_before(A, at(25)).await.unwrap(),
        PrunedEvents::default(),
        "what is kept is never counted again"
    );
    assert_eq!(tx.events_pruned_through(A).await.unwrap(), Some(ids[2]));
}
