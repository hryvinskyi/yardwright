//! An item that is part of another: how it becomes one, what that is refused for, and where the
//! subtasks go when their parent is merged into another item.

use yw_app::error::Missing;
use yw_domain::item::Subtask;

use super::*;

impl World {
    /// Makes `item` part of `parent`, or of nothing.
    async fn part_of(&self, item: ItemId, parent: Option<ItemId>) -> Result<(), AppError> {
        let edit = EditItemInput {
            parent: Some(parent.map_or(FieldEdit::Clear, FieldEdit::Set)),
            ..EditItemInput::new(item, reason("split up"))
        };
        let edited = self.app.edit_item.execute(&self.alice, edit).await;
        edited.map(|_| ())
    }

    /// Links `newer` to `older` as the same work.
    async fn same(&self, newer: ItemId, older: ItemId) {
        let link = LinkItemsInput {
            from: newer,
            to: older,
            kind: LinkKind::Same,
        };
        self.app
            .link_items
            .execute(&self.alice, link)
            .await
            .unwrap();
    }

    /// Every item that is part of another, with that other.
    async fn tree(&self) -> Vec<(ItemId, ItemId)> {
        let mut tx = self.store.begin().await.unwrap();
        let subtasks: Vec<Subtask> = tx.subtasks(self.project()).await.unwrap();
        subtasks.iter().map(|one| (one.item, one.parent)).collect()
    }
}

/// The event of an edit by alice that made `item`, part of `before` until then, part of `after`.
fn moved(
    world: &World,
    item: ItemId,
    why: &str,
    before: Option<ItemId>,
    after: Option<ItemId>,
) -> EventKind {
    let written = |parent: Option<ItemId>| parent.map(|parent| format!("#{parent}"));
    EventKind::ItemChanged(ItemChanged {
        item,
        by: world.alice.member,
        reason: reason(why),
        changes: vec![FieldChange {
            field: ItemField::Parent,
            before: written(before),
            after: written(after),
        }],
    })
}

#[tokio::test]
async fn a_new_item_is_part_of_the_one_its_creator_names_and_is_not_created_when_there_is_none() {
    let world = World::new().await;
    let parent = world.item(1).await;
    let new = |title: &str, parent| CreateItemInput {
        parent: Some(parent),
        ..CreateItemInput::new(None, Title::parse(title).unwrap())
    };
    let create = |input| world.app.create_item.execute(&world.alice, input);

    let made = create(new("Export the totals", parent)).await.unwrap();
    let made = made.item.item.id;
    assert_eq!(world.state(made).await.parent, Some(parent));
    let events = world.events().await;
    assert!(
        matches!(&events.last().unwrap().kind, EventKind::ItemCreated(created) if created.parent == Some(parent)),
        "{events:?}"
    );

    let refused = create(new("Page the archive", ItemId(9999))).await;
    assert!(
        matches!(
            refused,
            Err(AppError::NotFound(Missing::Item(ItemId(9999))))
        ),
        "{refused:?}"
    );
    assert_eq!(world.events().await.len(), events.len());
    let mut tx = world.store.begin().await.unwrap();
    assert_eq!(tx.queue(world.project()).await.unwrap().len(), 2);
}

#[tokio::test]
async fn an_item_becomes_part_of_another_unless_that_one_is_missing_or_part_of_it() {
    let world = World::new().await;
    let (top, middle, low) = (
        world.item(1).await,
        world.item(2).await,
        world.item(3).await,
    );
    let before = world.events().await.len();
    world.part_of(middle, Some(top)).await.unwrap();
    world.part_of(low, Some(middle)).await.unwrap();
    let made = [
        moved(&world, middle, "split up", None, Some(top)),
        moved(&world, low, "split up", None, Some(middle)),
    ];
    assert_eq!(world.kinds_after(before).await, made);

    for (item, parent, code) in [
        (top, low, "parent_cycle"),
        (top, top, "own_parent"),
        (top, ItemId(9999), "not_found"),
    ] {
        let refused = world.part_of(item, Some(parent)).await.unwrap_err();
        assert_eq!(refused.code(), code);
    }
    assert_eq!(world.kinds_after(before).await, made);
    assert_eq!(world.tree().await, [(middle, top), (low, middle)]);

    world.part_of(low, None).await.unwrap();
    assert_eq!(world.tree().await, [(middle, top)]);
}

#[tokio::test]
async fn an_item_taken_out_of_one_item_stays_where_somebody_put_it_meanwhile() {
    let world = World::new().await;
    let (first, second, part) = (
        world.item(1).await,
        world.item(2).await,
        world.item(3).await,
    );
    world.part_of(part, Some(second)).await.unwrap();
    let take_out_of = |parent| EditItemInput {
        title: Some(Title::parse("Round each line").unwrap()),
        parent: Some(FieldEdit::Clear),
        only_from_parent: Some(parent),
        ..EditItemInput::new(part, reason("work of its own"))
    };

    let edit = &world.app.edit_item;
    let left = edit.execute(&world.alice, take_out_of(first)).await;
    let changed: Vec<_> = left.unwrap().changes.iter().map(|one| one.field).collect();
    assert_eq!(changed, [ItemField::Title], "the rest of the edit is made");
    assert_eq!(world.tree().await, [(part, second)]);

    edit.execute(&world.alice, take_out_of(second))
        .await
        .unwrap();
    assert_eq!(world.tree().await, []);
}

#[tokio::test]
async fn merging_an_item_into_another_hands_its_subtasks_over_and_says_why_on_each() {
    let world = World::new().await;
    let top = world.item(1).await;
    let older = world.item(2).await;
    world.fakes.clock.advance(Duration::minutes(1));
    let newer = world.item(3).await;
    let (plain, branch) = (world.item(4).await, world.item(5).await);
    for (item, parent) in [
        (newer, top),
        (plain, newer),
        (branch, newer),
        (older, branch),
    ] {
        world.part_of(item, Some(parent)).await.unwrap();
    }
    let before = world.events().await.len();

    world.same(newer, older).await;

    let why = format!("#{newer} is the same work as #{older}.");
    assert_eq!(
        world.kinds_after(before).await[2..],
        [
            moved(&world, plain, &why, Some(newer), Some(older)),
            moved(&world, branch, &why, Some(newer), Some(top)),
        ],
        "after the link and the drop"
    );
    assert_eq!(
        world.tree().await,
        [(older, branch), (newer, top), (plain, older), (branch, top)],
        "the merged item stays where it was"
    );
}

#[tokio::test]
async fn an_item_that_was_finished_keeps_its_subtasks_when_it_is_called_the_same_work() {
    let world = World::new().await;
    let older = world.item(1).await;
    world.fakes.clock.advance(Duration::minutes(1));
    let (newer, part) = (world.item(2).await, world.item(3).await);
    world.part_of(part, Some(newer)).await.unwrap();
    let session = world.session(&world.bob, "laptop").await;
    world.claim(&world.bob, session, newer, &[]).await;
    world.app.complete.execute(&world.bob, newer).await.unwrap();

    world.same(newer, older).await;

    assert_eq!(world.tree().await, [(part, newer)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_two_edits_at_once_that_would_make_two_items_part_of_each_other_one_is_refused() {
    let world = Arc::new(World::new().await);
    let (one, other) = (world.item(1).await, world.item(2).await);
    let edit = |item, parent| {
        let world = world.clone();
        tokio::spawn(async move { world.part_of(item, Some(parent)).await })
    };
    let (first, second) = (edit(one, other), edit(other, one));
    let ends = [first.await.unwrap(), second.await.unwrap()];

    let refused: Vec<&str> = ends
        .iter()
        .filter_map(|end| end.as_ref().err().map(AppError::code))
        .collect();
    assert_eq!(refused, ["parent_cycle"]);
    assert_eq!(world.tree().await.len(), 1);
}
