//! Taking back how two items relate.

use std::slice::from_ref;

use yw_app::use_cases::UnlinkItemsInput;
use yw_domain::event::Unlinked;

use super::*;

impl World {
    /// Links `from` to `to` as alice.
    async fn linked(&self, from: ItemId, to: ItemId, kind: LinkKind) {
        let link = LinkItemsInput { from, to, kind };
        self.app
            .link_items
            .execute(&self.alice, link)
            .await
            .unwrap();
    }

    /// Bob takes back the link of `kind` between `item` and `other`, asked of `item`.
    async fn unlink(&self, item: ItemId, other: ItemId, kind: LinkKind) -> Result<bool, AppError> {
        let input = UnlinkItemsInput {
            item,
            other,
            kind,
            reason: reason("split another way"),
        };
        self.app.unlink_items.execute(&self.bob, input).await
    }

    /// The links from or to `item`, each by its ends and its kind.
    async fn links(&self, item: ItemId) -> Vec<(ItemId, ItemId, LinkKind)> {
        let mut tx = self.store.begin().await.unwrap();
        let links = tx.links_of(self.project(), item).await.unwrap();
        links
            .iter()
            .map(|link| (link.from, link.to, link.kind))
            .collect()
    }
}

#[tokio::test]
async fn a_link_is_taken_back_from_either_item_and_the_event_names_who_and_why() {
    let world = World::new().await;
    let (one, other) = (world.item(1).await, world.item(2).await);
    world.linked(one, other, LinkKind::FollowUp).await;
    world.linked(one, other, LinkKind::Sibling).await;
    let before = world.events().await.len();

    assert!(world.unlink(other, one, LinkKind::FollowUp).await.unwrap());

    let taken_back = EventKind::Unlinked(Unlinked {
        from: one,
        to: other,
        kind: LinkKind::FollowUp,
        by: world.bob.member,
        reason: reason("split another way"),
    });
    assert_eq!(world.kinds_after(before).await, from_ref(&taken_back));
    assert_eq!(world.links(one).await, [(one, other, LinkKind::Sibling)]);

    assert!(!world.unlink(other, one, LinkKind::FollowUp).await.unwrap());
    assert_eq!(world.kinds_after(before).await, [taken_back]);
}

#[tokio::test]
async fn of_two_links_that_face_each_other_the_one_recorded_on_the_item_asked_goes() {
    let world = World::new().await;
    let (one, other) = (world.item(1).await, world.item(2).await);
    world.linked(one, other, LinkKind::FollowUp).await;
    world.linked(other, one, LinkKind::FollowUp).await;

    assert!(world.unlink(other, one, LinkKind::FollowUp).await.unwrap());

    assert_eq!(world.links(one).await, [(one, other, LinkKind::FollowUp)]);
}

#[tokio::test]
async fn a_link_that_closed_an_item_stays_and_an_unknown_item_is_refused() {
    let world = World::new().await;
    let (one, other) = (world.item(1).await, world.item(2).await);
    world.linked(one, other, LinkKind::Same).await;
    let before = world.events().await.len();

    let stays = world.unlink(one, other, LinkKind::Same).await.unwrap_err();
    assert_eq!(stays.code(), "link_stays");
    let unknown = world.unlink(one, ItemId(9999), LinkKind::Twin).await;
    assert_eq!(unknown.unwrap_err().code(), "not_found");

    assert_eq!(world.links(one).await, [(one, other, LinkKind::Same)]);
    assert_eq!(world.events().await.len(), before);
}
