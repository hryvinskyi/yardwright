//! What members and agents read of work items over the SQLite store on a real file: the ready
//! list and the item list in queue order, page by page; the place a new item takes; an item's
//! context within a budget; the evidence given on it; and its history, read for one item among
//! many.

use yw_app::item_facts::PrState;
use yw_app::paging::{HistoryCursor, Page, PageSize, QueueCursor};
use yw_app::use_cases::{
    CompleteInput, GiveEvidenceInput, ItemContextInput, ItemListQuery, NamedNotReady, ReadyPage,
};
use yw_domain::event::EvidenceGiven;
use yw_domain::item::Evidence;

use super::*;

fn size(n: usize) -> PageSize {
    PageSize::new(n).unwrap()
}

fn ready_ids(page: &ReadyPage) -> Vec<ItemId> {
    page.ready.iter().map(|entry| entry.item.item.id).collect()
}

impl World {
    /// Creates an item of this priority, as alice.
    async fn item_of_priority(&self, n: u32, priority: u8) -> ItemId {
        let mut input = CreateItemInput::new(
            Some(ExternalRef::parse(&format!("gh:acme/widgets#{n}")).unwrap()),
            Title::parse(&format!("Work {n}")).unwrap(),
        );
        input.priority = Some(Priority::new(priority).unwrap());
        self.app
            .create_item
            .execute(&self.alice, input)
            .await
            .unwrap()
            .item
            .item
            .id
    }

    async fn ready_page(&self, page: Page<QueueCursor>) -> ReadyPage {
        self.app.ready.page(&self.bob, page).await.unwrap()
    }

    async fn note(&self, item: ItemId, text: &str) {
        self.app
            .add_note
            .execute(
                &self.bob,
                AddNoteInput {
                    item,
                    text: NoteText::parse(text).unwrap(),
                    publish: false,
                    source_key: None,
                    files: NoteFiles::default(),
                },
            )
            .await
            .unwrap();
    }

    async fn edit_summary(&self, item: ItemId, text: &str) {
        let mut edit = EditItemInput::new(item, reason("what the work is"));
        edit.summary = Some(Summary::parse(text).unwrap());
        self.app.edit_item.execute(&self.bob, edit).await.unwrap();
    }
}

#[tokio::test]
async fn a_moved_item_is_listed_ready_in_the_place_it_was_moved_to() {
    let world = World::new().await;
    let a = world.item(1).await;
    let b = world.item(2).await;
    let c = world.item(3).await;
    world
        .app
        .move_item
        .execute(
            &world.bob,
            MoveItemInput {
                item: c,
                to: MoveTo::Before(a),
                reason: reason("the outage first"),
            },
        )
        .await
        .unwrap();

    let page = world.ready_page(Page::first(PageSize::default())).await;
    assert_eq!(ready_ids(&page), [c, a, b]);
}

#[tokio::test]
async fn a_new_item_goes_after_the_last_of_its_priority_and_before_the_first_of_the_next() {
    let world = World::new().await;
    let zero = world.item_of_priority(1, 0).await;
    let one = world.item_of_priority(2, 1).await;
    let two = world.item_of_priority(3, 2).await;
    let three = world.item_of_priority(4, 3).await;

    let new = world.item_of_priority(5, 1).await;

    let page = world.ready_page(Page::first(PageSize::default())).await;
    assert_eq!(ready_ids(&page), [zero, one, new, two, three]);

    // The tail of the band is claimed, so it leaves the open items; the next item of the same
    // priority still takes a rank of its own after it, and a move between the two succeeds.
    let session = world.session(&world.bob, "laptop").await;
    world.claim(&world.bob, session, new, &[]).await;
    let newer = world.item_of_priority(6, 1).await;
    world
        .app
        .move_item
        .execute(
            &world.bob,
            MoveItemInput {
                item: three,
                to: MoveTo::After(new),
                reason: reason("between the two"),
            },
        )
        .await
        .unwrap();
    let mut tx = world.store.begin().await.unwrap();
    let queue: Vec<ItemId> = tx
        .queue(world.project())
        .await
        .unwrap()
        .into_iter()
        .map(|queued| queued.id)
        .collect();
    assert_eq!(queue, [zero, one, new, three, newer, two]);
}

#[tokio::test]
async fn an_admins_import_key_answers_the_item_it_made_unchanged_and_a_member_may_not_give_one() {
    let world = World::new().await;
    let key = SourceKey::parse("row-17").unwrap();
    let mut input = CreateItemInput::new(None, Title::parse("Totals round down").unwrap());
    input.import_key = Some(key.clone());
    input.severity = Some(Severity::S2);
    input.module = Some("billing".to_owned());
    input.environment = Some("production".to_owned());
    input.summary = Summary::parse("Invoices are a cent short.").unwrap();
    let made = world
        .app
        .create_item
        .execute(&world.alice, input.clone())
        .await
        .unwrap();
    assert!(made.created());
    let id = made.item.item.id;
    let stored = world.state(id).await;
    assert_eq!(stored.severity, Some(Severity::S2));
    assert_eq!(stored.module.as_ref().map(|m| m.as_str()), Some("billing"));
    assert_eq!(
        stored.environment.as_ref().map(|e| e.as_str()),
        Some("production")
    );
    assert_eq!(stored.summary.as_str(), "Invoices are a cent short.");

    let events = world.events().await.len();
    let mut again = input.clone();
    again.title = Title::parse("Another title").unwrap();
    let found = world
        .app
        .create_item
        .execute(&world.alice, again)
        .await
        .unwrap();
    assert!(!found.created());
    assert_eq!(found.item.item.id, id);
    assert_eq!(world.state(id).await, stored, "the item is left unchanged");
    assert_eq!(world.events().await.len(), events);

    let refused = world
        .app
        .create_item
        .execute(&world.bob, input)
        .await
        .unwrap_err();
    assert!(matches!(refused, AppError::Forbidden), "{refused:?}");
}

#[tokio::test]
async fn the_ready_list_is_read_twenty_at_a_time_in_order_with_a_cursor_to_the_next() {
    let world = World::new().await;
    let mut items = Vec::new();
    for n in 1..=150 {
        items.push(world.item(n).await);
    }

    let first = world.ready_page(Page::first(PageSize::default())).await;
    assert_eq!(ready_ids(&first), items[..20]);
    let cursor = first.next.clone().expect("more items follow");
    let second = world
        .ready_page(Page::after(
            QueueCursor::parse(&cursor.to_string()).unwrap(),
            PageSize::default(),
        ))
        .await;
    assert_eq!(ready_ids(&second), items[20..40]);

    let mut read = Vec::new();
    let mut page = Page::first(size(100));
    loop {
        let got = world.ready_page(page).await;
        read.extend(ready_ids(&got));
        match got.next {
            Some(next) => page = Page::after(next, size(100)),
            None => break,
        }
    }
    assert_eq!(
        read, items,
        "every item once, in order, and the last page has no cursor"
    );
}

#[tokio::test]
async fn a_held_item_is_left_out_of_the_ready_list_with_its_hold() {
    let world = World::new().await;
    let held = world.item(1).await;
    let free = world.item(2).await;
    world
        .app
        .hold_item
        .execute(
            &world.alice,
            HoldItemInput {
                item: held,
                wait: HoldAsk::NeedsPerson,
                text: hold_text("the customer decides the rounding"),
                source_key: None,
            },
        )
        .await
        .unwrap();

    let page = world.ready_page(Page::first(PageSize::default())).await;
    assert_eq!(ready_ids(&page), [free]);
    assert_eq!(page.excluded.len(), 1);
    assert_eq!(page.excluded[0].item.item.id, held);
    let [NamedNotReady::Held { holds }] = page.excluded[0].reasons.as_slice() else {
        panic!("not held: {:?}", page.excluded[0].reasons);
    };
    assert_eq!(holds.len(), 1);
    assert_eq!(holds[0].text.as_str(), "the customer decides the rounding");
}

#[tokio::test]
async fn items_of_the_stages_asked_are_listed_in_queue_order_page_by_page() {
    let world = World::new().await;
    let mut items = Vec::new();
    for n in 1..=30 {
        items.push(world.item(n).await);
    }
    let session = world.session(&world.bob, "laptop").await;
    world.claim(&world.bob, session, items[4], &[]).await;
    world
        .app
        .drop_item
        .execute(
            &world.alice,
            DropItemInput {
                item: items[7],
                reason: DropReason::parse("a duplicate").unwrap(),
            },
        )
        .await
        .unwrap();
    let query = ItemListQuery {
        stages: BTreeSet::from([Stage::Open, Stage::Claimed]),
        ..ItemListQuery::default()
    };

    let mut read = Vec::new();
    let mut page = Page::first(size(12));
    loop {
        let got = world
            .app
            .list_items
            .page(&world.bob, query.clone(), page)
            .await
            .unwrap();
        assert!(got.items.len() <= 12);
        read.extend(got.items.iter().map(|listed| listed.state.id));
        match got.next {
            Some(next) => page = Page::after(next, size(12)),
            None => break,
        }
    }
    let expected: Vec<ItemId> = items
        .iter()
        .copied()
        .filter(|item| *item != items[7])
        .collect();
    assert_eq!(read, expected);
}

#[tokio::test]
async fn an_item_whose_reference_names_an_issue_of_a_tracked_repository_is_read_and_listed_as_published()
 {
    let world = World::new().await;
    let tracked = world.item(1).await;
    let mut tx = world.store.begin().await.unwrap();
    let document: SettingsDocument = serde_json::from_str(
        r#"{"repos":[{"id":"widgets","remote":"https://github.com/acme/widgets"},
                     {"id":"gadgets","remote":"https://github.com/acme/gadgets"}],
            "tracker":{"kind":"github",
                       "board":{"owner":"acme","number":3,"owner_type":"organization"},
                       "repos":["acme/widgets"],"default_repo":"acme/widgets","reader":"alice"}}"#,
    )
    .unwrap();
    tx.put_settings(world.project(), &document).await.unwrap();
    tx.commit().await.unwrap();
    let untracked = world
        .app
        .create_item
        .execute(
            &world.alice,
            CreateItemInput::new(
                Some(ExternalRef::parse("gh:acme/gadgets#2").unwrap()),
                Title::parse("Work 2").unwrap(),
            ),
        )
        .await
        .unwrap()
        .item
        .item
        .id;
    let context = |item| {
        world.app.item_context.execute(
            &world.bob,
            ItemContextInput {
                item,
                notes_budget: 1_000,
            },
        )
    };
    assert_eq!(
        context(tracked).await.unwrap().published,
        Some(ExternalRef::parse("gh:acme/widgets#1").unwrap())
    );
    assert_eq!(context(untracked).await.unwrap().published, None);
    for (published, expected) in [(true, vec![tracked]), (false, vec![untracked])] {
        let page = world
            .app
            .list_items
            .page(
                &world.bob,
                ItemListQuery {
                    published: Some(published),
                    ..ItemListQuery::default()
                },
                Page::first(size(10)),
            )
            .await
            .unwrap();
        let listed: Vec<(ItemId, Option<ExternalRef>)> = page
            .items
            .iter()
            .map(|listed| (listed.state.id, listed.published.clone()))
            .collect();
        let shown: Vec<ItemId> = listed.iter().map(|(id, _)| *id).collect();
        assert_eq!(shown, expected, "published: {published}");
        assert_eq!(
            listed[0].1.is_some(),
            published,
            "each listed item says whether it is published"
        );
    }
}

#[tokio::test]
async fn the_context_holds_the_newest_notes_its_budget_fits_and_counts_the_ones_left_out() {
    let world = World::new().await;
    let item = world.item(1).await;
    let other = world.item(2).await;
    world.edit_summary(item, "Invoices are a cent short.").await;
    world
        .app
        .hold_item
        .execute(
            &world.alice,
            HoldItemInput {
                item,
                wait: HoldAsk::NeedsPerson,
                text: hold_text("the customer decides the rounding"),
                source_key: None,
            },
        )
        .await
        .unwrap();
    world
        .app
        .link_items
        .execute(
            &world.alice,
            LinkItemsInput {
                from: other,
                to: item,
                kind: LinkKind::FollowUp,
            },
        )
        .await
        .unwrap();
    let mut notes = Vec::new();
    for n in 0..30 {
        let text = format!("{n:02} {}", "x".repeat(97));
        world.note(item, &text).await;
        notes.push(text);
    }
    let session = world.session(&world.bob, "laptop").await;
    world.claim(&world.bob, session, item, &[]).await;
    let merged_pr = PrRef::parse("acme/widgets#7").unwrap();
    let open_pr = PrRef::parse("acme/widgets#8").unwrap();
    world.review(&world.bob, item, &merged_pr).await;
    world.review(&world.bob, item, &open_pr).await;
    world.report(&merged_pr, merged()).await;

    let context = world
        .app
        .item_context
        .execute(
            &world.alice,
            ItemContextInput {
                item,
                notes_budget: 1_000,
            },
        )
        .await
        .unwrap();

    assert_eq!(context.state.id, item);
    assert_eq!(context.state.summary.as_str(), "Invoices are a cent short.");
    assert_eq!(context.state.stage, Stage::InReview);
    assert_eq!(context.state.holds.len(), 1);
    assert_eq!(context.links.len(), 1);
    assert_eq!(
        (context.links[0].from, context.links[0].kind),
        (other, LinkKind::FollowUp)
    );
    let prs: Vec<(String, PrState)> = context
        .computed
        .pull_requests
        .iter()
        .map(|reported| (reported.pr.to_string(), reported.state))
        .collect();
    assert_eq!(
        prs,
        [
            ("acme/widgets#7".to_owned(), PrState::Merged),
            ("acme/widgets#8".to_owned(), PrState::Open),
        ]
    );
    let shown: Vec<&str> = context
        .notes
        .iter()
        .map(|named| named.note.text.as_str())
        .collect();
    let newest: Vec<&str> = notes.iter().rev().take(10).map(String::as_str).collect();
    assert_eq!(
        shown, newest,
        "the ten newest notes of 100 bytes fill 1,000 bytes"
    );
    assert_eq!(context.notes_left_out, 20);
    assert_eq!(context.notes[0].author.as_str(), "bob");
}

#[tokio::test]
async fn evidence_given_at_completion_or_after_it_is_kept_once_and_shown_by_its_head_and_size() {
    let world = World::new().await;
    let item = world.item(1).await;
    let session = world.session(&world.bob, "laptop").await;
    world.claim(&world.bob, session, item, &[]).await;
    let text = format!("Checked on staging: {}", "ok ".repeat(2_000));
    let evidence = Evidence::parse(&text).unwrap();
    let before = world.events().await.len();

    world
        .app
        .complete
        .execute(
            &world.bob,
            CompleteInput {
                item,
                evidence: Some(evidence.clone()),
            },
        )
        .await
        .unwrap();

    let kinds = world.kinds_after(before).await;
    let given = kinds
        .iter()
        .position(|kind| matches!(kind, EventKind::EvidenceGiven(EvidenceGiven { item: i, .. }) if *i == item))
        .expect("the evidence is recorded");
    let completed = kinds
        .iter()
        .position(|kind| matches!(kind, EventKind::Completed(_)))
        .expect("the claim is completed");
    assert!(
        given < completed,
        "the evidence comes before the completion"
    );
    assert_eq!(world.state(item).await.evidence.len(), 1);

    let after = world.events().await.len();
    let again = world
        .app
        .give_evidence
        .execute(
            &world.alice,
            GiveEvidenceInput {
                item,
                evidence: evidence.clone(),
            },
        )
        .await
        .unwrap();
    assert!(!again.recorded, "the same evidence twice is one");
    assert_eq!(world.events().await.len(), after);
    let later = Evidence::parse("Checked on production: totals match.").unwrap();
    let taken = world
        .app
        .give_evidence
        .execute(
            &world.alice,
            GiveEvidenceInput {
                item,
                evidence: later,
            },
        )
        .await
        .unwrap();
    assert!(taken.recorded, "a done item takes other evidence");

    let context = world
        .app
        .item_context
        .execute(
            &world.alice,
            ItemContextInput {
                item,
                notes_budget: 0,
            },
        )
        .await
        .unwrap();
    let shown: Vec<(usize, usize, &str)> = context
        .evidence
        .iter()
        .map(|excerpt| (excerpt.head.len(), excerpt.size, excerpt.by.as_str()))
        .collect();
    assert_eq!(shown, [(1_000, text.len(), "bob"), (36, 36, "alice"),]);
    assert_eq!(context.evidence[0].head, text[..1_000]);
}

#[tokio::test]
async fn an_items_history_is_its_own_events_newest_first_page_by_page() {
    let world = World::new().await;
    let item = world.item(1).await;
    let other = world.item(2).await;
    for n in 0..3 {
        world.note(other, &format!("other {n}")).await;
        world.note(item, &format!("mine {n}")).await;
    }
    world.edit_summary(other, "Not this one.").await;
    world.edit_summary(item, "This one.").await;

    let mut read = Vec::new();
    let mut page = Page::<HistoryCursor>::first(size(2));
    loop {
        let got = world
            .app
            .item_history
            .execute(&world.bob, item, page)
            .await
            .unwrap();
        assert!(got.events.len() <= 2);
        read.extend(got.events.into_iter().map(|named| named.event));
        match got.next {
            Some(next) => {
                page = Page::after(HistoryCursor::parse(&next.to_string()).unwrap(), size(2));
            }
            None => break,
        }
    }

    let mine: Vec<yw_domain::event::Event> = world
        .events()
        .await
        .into_iter()
        .rev()
        .filter(|event| event.kind.items().contains(&item))
        .collect();
    assert_eq!(mine.len(), 5, "created, three notes and the edit");
    assert_eq!(read, mine);
}

/// A batch from the board listing each reference with its priority.
fn listed(items: &[(u32, u8)]) -> ImportBatch {
    let items = items
        .iter()
        .map(|(n, priority)| ReportedItem {
            reference: ExternalRef::parse(&format!("gh:acme/widgets#{n}")).unwrap(),
            title: Title::parse(&format!("Imported {n}")).unwrap(),
            closed: false,
            listing: Some(Listing {
                areas_hint: Vec::new(),
                priority: Priority::new(*priority).unwrap(),
                source_status: None,
                blocked_by: Vec::new(),
            }),
        })
        .collect();
    ImportBatch::new(Some(SourceId::parse("board").unwrap()), false, items).unwrap()
}

#[tokio::test]
async fn an_imported_item_is_placed_by_its_priority_and_an_updated_one_keeps_its_place() {
    let world = World::new().await;
    let zero = world.item_of_priority(1, 0).await;
    let one = world.item_of_priority(2, 1).await;
    let two = world.item_of_priority(3, 2).await;

    world
        .app
        .upsert_items
        .execute(&world.bot, listed(&[(11, 1), (12, 2), (13, 0), (14, 1)]))
        .await
        .unwrap();

    let id = |n: u32| {
        let world = &world;
        async move {
            let mut tx = world.store.begin().await.unwrap();
            tx.item_by_ref(
                world.project(),
                &ExternalRef::parse(&format!("gh:acme/widgets#{n}")).unwrap(),
            )
            .await
            .unwrap()
            .unwrap()
            .id
        }
    };
    let (eleven, twelve, thirteen, fourteen) =
        (id(11).await, id(12).await, id(13).await, id(14).await);
    let expected = [zero, thirteen, one, eleven, fourteen, two, twelve];
    let page = world.ready_page(Page::first(PageSize::default())).await;
    assert_eq!(
        ready_ids(&page),
        expected,
        "each after the last of its priority, a batch's equals in the batch's order"
    );

    world
        .app
        .upsert_items
        .execute(&world.bot, listed(&[(11, 1), (12, 0), (13, 0), (14, 1)]))
        .await
        .unwrap();
    let page = world.ready_page(Page::first(PageSize::default())).await;
    assert_eq!(
        ready_ids(&page),
        expected,
        "an updated item keeps its place"
    );
}
