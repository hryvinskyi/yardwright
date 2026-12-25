//! Who follows an item by what they do to it, and the news they read of it.

use yw_app::use_cases::{ItemContextInput, MOST_COUNTED, MOST_LISTED, ReactToNoteInput};
use yw_domain::event::Released;
use yw_domain::item::Reaction;

use super::*;

impl World {
    async fn follows(&self, actor: &Actor, item: ItemId) -> bool {
        let input = ItemContextInput {
            item,
            notes_budget: 0,
        };
        let context = self.app.item_context.execute(actor, input).await;
        context.unwrap().following
    }

    async fn follow(&self, actor: &Actor, item: ItemId, following: bool) {
        let follow = &self.app.follow_item;
        follow.execute(actor, item, following).await.unwrap();
    }

    async fn write_note(&self, actor: &Actor, item: ItemId, key: Option<&str>) {
        let input = AddNoteInput {
            item,
            text: NoteText::parse("Off by a cent.").unwrap(),
            publish: false,
            source_key: key.map(|key| SourceKey::parse(key).unwrap()),
            files: NoteFiles::default(),
        };
        self.app.add_note.execute(actor, input).await.unwrap();
    }

    /// An item nobody follows: made for a reference of the tracker.
    async fn unfollowed(&self, n: u32) -> ItemId {
        let item = self.item(n).await;
        for actor in [&self.alice, &self.bob] {
            assert!(!self.follows(actor, item).await);
        }
        item
    }

    /// The names of alice's news, newest first, each with who did it.
    async fn told(&self, unread: bool) -> Vec<(&'static str, Option<String>)> {
        let list = self.app.news.list(&self.alice, unread).await.unwrap();
        let news = list.news.iter();
        news.map(|news| {
            (
                news.event.event.kind.name(),
                news.by.as_ref().map(ToString::to_string),
            )
        })
        .collect()
    }

    /// Records `count` releases of the item by `actor`, as if they had happened.
    async fn releases(&self, actor: &Actor, item: ItemId, count: usize) {
        let mut tx = self.store.begin().await.unwrap();
        let kind = EventKind::Released(Released {
            item,
            member: actor.member,
        });
        for _ in 0..count {
            tx.append_event(self.project(), self.fakes.clock.now(), &kind)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn making_claiming_taking_over_and_noting_an_item_begin_a_follow_and_reading_does_not() {
    let world = World::new().await;
    let input = CreateItemInput::new(None, Title::parse("Round the totals").unwrap());
    let made = world.app.create_item.execute(&world.bob, input).await;
    let made = made.unwrap().item.item.id;
    assert!(world.follows(&world.bob, made).await);
    assert!(!world.follows(&world.alice, made).await);

    let mut import = CreateItemInput::new(None, Title::parse("Export the totals").unwrap());
    import.import_key = Some(SourceKey::parse("sheet:7").unwrap());
    let imported = world.app.create_item.execute(&world.alice, import).await;
    let imported = imported.unwrap().item.item.id;
    assert!(
        !world.follows(&world.alice, imported).await,
        "a program made the item"
    );

    let claimed = world.unfollowed(1).await;
    let desktop = world.session(&world.bob, "desktop").await;
    world.claim(&world.bob, desktop, claimed, &[]).await;
    assert!(world.follows(&world.bob, claimed).await);

    world.fakes.clock.advance(Duration::days(30));
    let laptop = world.session(&world.alice, "laptop").await;
    let taken = TakeOverInput {
        item: claimed,
        session: laptop,
        reason: None,
        areas: Vec::new(),
        kind: None,
    };
    let taken = world.app.take_over.execute(&world.alice, taken).await;
    taken.unwrap();
    assert!(world.follows(&world.alice, claimed).await);

    let noted = world.unfollowed(2).await;
    world.write_note(&world.alice, noted, Some("mail-1")).await;
    assert!(
        !world.follows(&world.alice, noted).await,
        "a program recorded the note"
    );
    world.write_note(&world.alice, noted, None).await;
    assert!(world.follows(&world.alice, noted).await);

    let mut tx = world.store.begin().await.unwrap();
    let notes = tx.notes_of(world.project(), noted).await.unwrap();
    drop(tx);
    let reaction = ReactToNoteInput {
        item: noted,
        note: notes[0].note.id,
        reaction: Reaction::Agree,
        given: true,
    };
    let react = &world.app.react_to_note;
    assert!(react.execute(&world.bob, reaction).await.unwrap());
    assert!(!world.follows(&world.bob, noted).await);
}

#[tokio::test]
async fn a_member_who_ended_a_follow_follows_again_only_when_they_say_so() {
    let world = World::new().await;
    let item = world.item(1).await;
    world.follow(&world.alice, item, true).await;
    world.follow(&world.alice, item, false).await;
    let laptop = world.session(&world.alice, "laptop").await;
    world.claim(&world.alice, laptop, item, &[]).await;
    world.write_note(&world.alice, item, None).await;
    assert!(!world.follows(&world.alice, item).await);
    world.follow(&world.alice, item, true).await;
    assert!(world.follows(&world.alice, item).await);
}

#[tokio::test]
async fn a_follower_is_told_what_others_did_and_never_what_they_did_themself() {
    let world = World::new().await;
    let item = world.item(1).await;
    world.write_note(&world.bob, item, None).await;
    world.follow(&world.alice, item, true).await;
    assert_eq!(world.told(false).await, [], "bob wrote before she followed");

    world.write_note(&world.bob, item, None).await;
    let desktop = world.session(&world.bob, "desktop").await;
    world.claim(&world.bob, desktop, item, &[]).await;
    let pr = PrRef::parse("acme/widgets#7").unwrap();
    world.review(&world.bob, item, &pr).await;
    world.report(&pr, merged()).await;
    world
        .releases(&world.alice, item, 10 * MOST_LISTED + 50)
        .await;

    let bob = || Some("bob".to_owned());
    let told = world.told(false).await;
    assert_eq!(told[0], ("completed_by_merge", None));
    assert_eq!(
        told[told.len() - 2..],
        [("claimed", bob()), ("note_added", bob())]
    );
    assert!(told.contains(&("review_started", bob())), "{told:?}");
    assert!(told.iter().all(|(_, by)| by.as_deref() != Some("alice")));
    let unread = world.app.news.unread(&world.alice).await.unwrap();
    assert_eq!((unread.count, unread.more), (told.len(), false));
    let of_bob = world.app.news.list(&world.bob, false).await.unwrap();
    let of_bob: Vec<&str> = of_bob
        .news
        .iter()
        .map(|news| news.event.event.kind.name())
        .collect();
    assert_eq!(of_bob[0], "released", "alice's acts are news to bob");
}

#[tokio::test]
async fn news_names_both_items_of_a_link_and_leads_to_the_one_followed() {
    let world = World::new().await;
    let (followed, other) = (world.item(1).await, world.item(2).await);
    world.follow(&world.alice, followed, true).await;
    let link = LinkItemsInput {
        from: other,
        to: followed,
        kind: LinkKind::Sibling,
    };
    world
        .app
        .link_items
        .execute(&world.bob, link)
        .await
        .unwrap();
    let list = world.app.news.list(&world.alice, false).await.unwrap();
    let [news] = list.news.as_slice() else {
        panic!("one link is one piece of news: {list:?}");
    };
    assert_eq!(news.item.id, followed);
    assert_eq!(news.other.as_ref().map(|other| other.id), Some(other));
}

#[tokio::test]
async fn news_is_read_one_by_one_or_up_to_what_was_shown_and_what_comes_later_stays_unread() {
    let world = World::new().await;
    let (item, unfollowed) = (world.item(1).await, world.item(2).await);
    world.follow(&world.alice, item, true).await;
    world.releases(&world.alice, item, 1).await;
    world.releases(&world.bob, unfollowed, 1).await;
    world.releases(&world.bob, item, 3).await;
    let news = &world.app.news;
    let shown = news.list(&world.alice, true).await.unwrap();
    assert_eq!(shown.news.len(), 3);

    let every: BTreeSet<EventId> = world.events().await.iter().map(|event| event.id).collect();
    let newest = shown.news[0].event.event.id;
    let not_hers = every.into_iter().filter(|id| *id != newest);
    let one_of_hers = shown.news[1].event.event.id;
    let opened = not_hers.filter(|id| *id != one_of_hers).collect();
    news.open(&world.alice, opened).await.unwrap();
    let left = news.list(&world.alice, true).await.unwrap();
    let left: Vec<EventId> = left.news.iter().map(|news| news.event.event.id).collect();
    assert_eq!(left, [newest, one_of_hers]);
    assert_eq!(world.told(false).await.len(), 3, "read news is still told");

    world.releases(&world.bob, item, 1).await;
    let through = shown.through.unwrap();
    news.read_through(&world.alice, through).await.unwrap();
    assert_eq!(world.told(true).await.len(), 1);

    let beyond = EventId(u64::MAX >> 1);
    news.read_through(&world.alice, beyond).await.unwrap();
    assert_eq!(world.told(true).await, []);
    world.releases(&world.bob, item, 1).await;
    assert_eq!(world.told(true).await.len(), 1, "it had not happened yet");
}

#[tokio::test]
async fn a_list_and_a_count_say_when_there_is_more_than_they_hold() {
    let world = World::new().await;
    let item = world.item(1).await;
    world.follow(&world.alice, item, true).await;
    let news = &world.app.news;
    let read = async || {
        let list = news.list(&world.alice, false).await.unwrap();
        let unread = news.unread(&world.alice).await.unwrap();
        (list.news.len(), list.more, unread.count, unread.more)
    };
    world.releases(&world.bob, item, MOST_COUNTED).await;
    assert_eq!(read().await, (MOST_COUNTED, false, MOST_COUNTED, false));
    world.releases(&world.bob, item, 1).await;
    assert_eq!(read().await, (MOST_LISTED, false, MOST_COUNTED, true));
    world.releases(&world.bob, item, 1).await;
    assert_eq!(read().await, (MOST_LISTED, true, MOST_COUNTED, true));
}

#[tokio::test]
async fn an_integration_follows_nothing_and_reads_no_news() {
    let world = World::new().await;
    let item = world.item(1).await;
    let (follow, news) = (&world.app.follow_item, &world.app.news);
    let refused = [
        follow.execute(&world.bot, item, true).await,
        news.list(&world.bot, false).await.map(drop),
        news.unread(&world.bot).await.map(drop),
        news.open(&world.bot, BTreeSet::new()).await,
        news.read_through(&world.bot, EventId(1)).await,
    ];
    for refusal in refused {
        assert_eq!(refusal.unwrap_err().code(), "forbidden");
    }
    let absent = follow.execute(&world.alice, ItemId(9_999), true).await;
    assert_eq!(absent.unwrap_err().code(), "not_found");
}

#[tokio::test]
async fn a_removed_member_follows_nothing_any_more() {
    let world = World::new().await;
    let item = world.item(1).await;
    for actor in [&world.alice, &world.bob] {
        world.follow(actor, item, true).await;
    }
    let remove = &world.app.remove_member;
    let bob = Handle::parse("bob").unwrap();
    remove.execute(&world.alice, &bob).await.unwrap();
    let mut tx = world.store.begin().await.unwrap();
    let project = world.project();
    assert!(!tx.follows(project, item, world.bob.member).await.unwrap());
    assert!(tx.follows(project, item, world.alice.member).await.unwrap());
}
