//! The contract of who follows an item and of the news they read, run against both stores like every
//! other case of the contract.

use std::collections::BTreeSet;

use super::*;

use yw_app::ports::Tx;
use yw_app::records::{FollowedBy, WhichNews};
use yw_domain::event::{CompletedByMerge, Linked, Released, Renewed};
use yw_domain::item::LinkKind;

contract!(
    a_follow_begins_once_and_one_that_was_ended_is_brought_back_by_hand_alone,
    news_is_what_happened_to_the_followed_items_since_each_follow_began_newest_first,
    a_members_own_acts_are_no_news_to_them_and_take_no_place_among_what_others_did,
    unread_news_is_counted_no_further_than_asked_an_event_of_two_items_once,
    an_event_of_two_followed_items_is_read_once_under_the_first_followed_by_then,
    news_is_read_one_by_one_and_up_to_an_event_and_never_unread_again,
    what_a_member_follows_and_read_is_forgotten_and_nobody_elses,
    a_follow_of_a_missing_item_fails_the_commit,
);

/// Bob's release of the item, news to every other follower.
fn released(item: ItemId) -> EventKind {
    EventKind::Released(Released { item, member: BOB })
}

/// The merge that completed the item, news to every follower.
fn merged(item: ItemId) -> EventKind {
    EventKind::CompletedByMerge(CompletedByMerge { item, member: BOB })
}

async fn happened(tx: &mut dyn Tx, project: ProjectId, kinds: &[EventKind]) -> Vec<EventId> {
    let mut ids = Vec::new();
    for kind in kinds {
        ids.push(tx.append_event(project, at(20), kind).await.unwrap());
    }
    ids
}

/// The member's news: each event with its item and whether it was read.
async fn news(
    tx: &mut dyn Tx,
    member: MemberId,
    which: &WhichNews,
) -> Vec<(EventId, ItemId, bool)> {
    let found = tx.news_of(A, member, which, 100).await.unwrap();
    found
        .into_iter()
        .map(|news| (news.event.id, news.item, news.read))
        .collect()
}

async fn a_follow_begins_once_and_one_that_was_ended_is_brought_back_by_hand_alone(
    store: Arc<dyn Store>,
) {
    use FollowedBy::{Deed, Hand};
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let before = happened(&mut *tx, A, &[released(FIRST)]).await;
    assert!(tx.follow(A, FIRST, ALICE, Deed).await.unwrap());
    let after = happened(&mut *tx, A, &[released(FIRST)]).await;
    for by in [Deed, Hand] {
        assert!(!tx.follow(A, FIRST, ALICE, by).await.unwrap(), "{by:?}");
    }
    assert!(tx.follows(A, FIRST, ALICE).await.unwrap());
    assert!(!tx.follows(A, SECOND, ALICE).await.unwrap());
    assert!(!tx.follows(A, FIRST, BOB).await.unwrap());
    assert_eq!(
        news(&mut *tx, ALICE, &WhichNews::All).await,
        [(after[0], FIRST, false)],
        "following again moves the start of the follow nowhere, and {before:?} came before it"
    );

    tx.unfollow(A, FIRST, ALICE).await.unwrap();
    tx.unfollow(A, SECOND, ALICE).await.unwrap();
    assert_eq!(news(&mut *tx, ALICE, &WhichNews::All).await, []);
    for item in [FIRST, SECOND] {
        assert!(!tx.follow(A, item, ALICE, Deed).await.unwrap());
        assert!(!tx.follows(A, item, ALICE).await.unwrap());
        assert!(tx.follow(A, item, ALICE, Hand).await.unwrap());
        assert!(tx.follows(A, item, ALICE).await.unwrap());
    }
    assert_eq!(
        news(&mut *tx, ALICE, &WhichNews::All).await,
        [],
        "a follow that begins again begins now"
    );
    tx.commit().await.unwrap();
}

async fn news_is_what_happened_to_the_followed_items_since_each_follow_began_newest_first(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    assert!(tx.follow(A, FIRST, ALICE, FollowedBy::Hand).await.unwrap());
    let early = happened(&mut *tx, A, &[released(FIRST), released(SECOND)]).await;
    assert!(tx.follow(A, SECOND, ALICE, FollowedBy::Hand).await.unwrap());
    let later = happened(
        &mut *tx,
        A,
        &[
            released(SECOND),
            released(THIRD),
            EventKind::SettingsChanged(SettingsChanged { by: BOB }),
            EventKind::Renewed(Renewed {
                item: FIRST,
                member: BOB,
                session: BOB_LAPTOP,
                host: HostName::parse("laptop").unwrap(),
                areas: Default::default(),
            }),
            released(FIRST),
        ],
    )
    .await;
    assert!(tx.follow(B, GADGET, DAVE, FollowedBy::Hand).await.unwrap());
    happened(&mut *tx, B, &[released(GADGET)]).await;
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(
        news(&mut *tx, ALICE, &WhichNews::All).await,
        [
            (later[4], FIRST, false),
            (later[0], SECOND, false),
            (early[0], FIRST, false),
        ]
    );
    let newest = tx.news_of(A, ALICE, &WhichNews::All, 1).await.unwrap();
    assert_eq!(newest.len(), 1);
    assert_eq!(newest[0].event.id, later[4]);
    assert_eq!(newest[0].event.kind, released(FIRST));
    assert_eq!(news(&mut *tx, BOB, &WhichNews::All).await, []);
}

async fn a_members_own_acts_are_no_news_to_them_and_take_no_place_among_what_others_did(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for member in [ALICE, BOB] {
        assert!(tx.follow(A, FIRST, member, FollowedBy::Hand).await.unwrap());
    }
    let merged = happened(&mut *tx, A, &[merged(FIRST)]).await;
    let released = happened(&mut *tx, A, &[(); 3].map(|()| released(FIRST))).await;
    let all = WhichNews::All;
    assert_eq!(news(&mut *tx, ALICE, &all).await.len(), 4);
    assert_eq!(news(&mut *tx, BOB, &all).await, [(merged[0], FIRST, false)]);
    let one = tx.news_of(A, BOB, &all, 1).await.unwrap();
    assert_eq!(one.len(), 1, "his releases do not stand before it");
    let these = WhichNews::These(released.iter().chain(&merged).copied().collect());
    assert_eq!(news(&mut *tx, BOB, &these).await.len(), 1);
}

async fn unread_news_is_counted_no_further_than_asked_an_event_of_two_items_once(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for item in [FIRST, SECOND] {
        assert!(tx.follow(A, item, ALICE, FollowedBy::Hand).await.unwrap());
    }
    let linked = EventKind::Linked(Linked {
        from: FIRST,
        to: SECOND,
        kind: LinkKind::Sibling,
        by: BOB,
    });
    let ids = happened(
        &mut *tx,
        A,
        &[linked, released(FIRST), released(SECOND), released(THIRD)],
    )
    .await;
    assert_eq!(tx.unread_news(A, ALICE, 100).await.unwrap(), 3);
    assert_eq!(tx.unread_news(A, ALICE, 2).await.unwrap(), 2);
    assert_eq!(tx.unread_news(A, BOB, 100).await.unwrap(), 0);
    tx.open_news(A, ALICE, &BTreeSet::from([ids[2]]))
        .await
        .unwrap();
    tx.read_news_through(A, ALICE, ids[0]).await.unwrap();
    assert_eq!(tx.unread_news(A, ALICE, 100).await.unwrap(), 1);
}

async fn an_event_of_two_followed_items_is_read_once_under_the_first_followed_by_then(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let linked = |from, to| {
        EventKind::Linked(Linked {
            from,
            to,
            kind: LinkKind::Sibling,
            by: BOB,
        })
    };
    let mut tx = store.begin().await.unwrap();
    assert!(tx.follow(A, SECOND, ALICE, FollowedBy::Hand).await.unwrap());
    let early = happened(&mut *tx, A, &[linked(FIRST, SECOND)]).await;
    assert!(tx.follow(A, FIRST, ALICE, FollowedBy::Hand).await.unwrap());
    let later = happened(&mut *tx, A, &[linked(FIRST, SECOND), linked(THIRD, FIRST)]).await;
    assert_eq!(
        news(&mut *tx, ALICE, &WhichNews::All).await,
        [
            (later[1], FIRST, false),
            (later[0], FIRST, false),
            (early[0], SECOND, false),
        ]
    );
}

async fn news_is_read_one_by_one_and_up_to_an_event_and_never_unread_again(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for member in [ALICE, BOB] {
        assert!(tx.follow(A, FIRST, member, FollowedBy::Hand).await.unwrap());
    }
    let ids = happened(&mut *tx, A, &[(); 4].map(|()| merged(FIRST))).await;
    let third = BTreeSet::from([ids[2]]);
    tx.open_news(A, ALICE, &third).await.unwrap();
    tx.open_news(A, ALICE, &third).await.unwrap();
    tx.read_news_through(A, ALICE, ids[0]).await.unwrap();
    let unread = |ids: &[EventId]| -> Vec<(EventId, ItemId, bool)> {
        ids.iter().map(|id| (*id, FIRST, false)).collect()
    };
    let which = WhichNews::Unread;
    assert_eq!(
        news(&mut *tx, ALICE, &which).await,
        unread(&[ids[3], ids[1]])
    );
    let these = WhichNews::These(BTreeSet::from([ids[2], ids[3]]));
    assert_eq!(
        news(&mut *tx, ALICE, &these).await,
        [(ids[3], FIRST, false), (ids[2], FIRST, true)]
    );

    tx.read_news_through(A, ALICE, ids[2]).await.unwrap();
    tx.read_news_through(A, ALICE, ids[0]).await.unwrap();
    assert_eq!(news(&mut *tx, ALICE, &which).await, unread(&[ids[3]]));
    assert_eq!(news(&mut *tx, BOB, &which).await.len(), 4, "bob read none");
    tx.commit().await.unwrap();
}

async fn what_a_member_follows_and_read_is_forgotten_and_nobody_elses(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for member in [ALICE, BOB] {
        assert!(tx.follow(A, FIRST, member, FollowedBy::Hand).await.unwrap());
    }
    let ids = happened(&mut *tx, A, &[(); 3].map(|()| merged(FIRST))).await;
    for member in [ALICE, BOB] {
        tx.read_news_through(A, member, ids[0]).await.unwrap();
        tx.open_news(A, member, &BTreeSet::from([ids[2]]))
            .await
            .unwrap();
    }
    tx.forget_news_of(A, ALICE).await.unwrap();
    assert!(!tx.follows(A, FIRST, ALICE).await.unwrap());
    let read = |by: [bool; 3]| -> Vec<(EventId, ItemId, bool)> {
        let newest_first = ids.iter().zip(by).rev();
        newest_first.map(|(id, read)| (*id, FIRST, read)).collect()
    };
    assert_eq!(
        news(&mut *tx, BOB, &WhichNews::All).await,
        read([true, false, true])
    );

    assert!(tx.follow(A, FIRST, ALICE, FollowedBy::Deed).await.unwrap());
    let again = happened(&mut *tx, A, &[released(FIRST)]).await;
    assert_eq!(
        news(&mut *tx, ALICE, &WhichNews::All).await,
        [(again[0], FIRST, false)]
    );
    tx.commit().await.unwrap();
}

async fn a_follow_of_a_missing_item_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    tx.follow(A, GADGET, ALICE, FollowedBy::Hand).await.unwrap();
    assert!(tx.commit().await.is_err());
}
