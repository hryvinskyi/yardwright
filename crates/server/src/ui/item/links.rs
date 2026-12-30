//! The links of an item as the page lists them: the other item and how it relates to this one,
//! worded for the direction the link was recorded in.

use std::collections::BTreeMap;

use serde::Serialize;

use yw_app::records::ItemRecord;
use yw_domain::ids::ItemId;
use yw_domain::item::{Link, LinkKind};

use crate::ui::links::{LinkContext, TicketView};

/// A link of the item.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct LinkRow {
    /// How the other item relates to this one.
    pub relation: &'static str,
    /// The other item.
    pub other: TicketView,
    /// Its title.
    pub title: String,
    /// The item the link was recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How the two relate, as the link was recorded.
    pub kind: LinkKind,
    /// Whether it may be taken back.
    pub removable: bool,
}

impl LinkRow {
    /// The row of `link` on the item `of`: the link is outgoing when it was recorded on `of`,
    /// incoming when it points to it.
    ///
    /// `mentioned` holds the item at its other end.
    pub fn of(
        link: &Link,
        of: ItemId,
        mentioned: &BTreeMap<ItemId, ItemRecord>,
        links: &LinkContext,
    ) -> Self {
        let outgoing = link.from == of;
        let other = if outgoing { link.to } else { link.from };
        Self {
            relation: relation(link.kind, outgoing),
            other: TicketView::of_item(other, links),
            title: mentioned
                .get(&other)
                .map(|item| item.title.as_str().to_owned())
                .unwrap_or_default(),
            from: link.from,
            to: link.to,
            kind: link.kind,
            removable: link.kind.may_be_removed(),
        }
    }
}

/// How a link of this kind reads before the other item's name, for the item it was recorded on
/// (`outgoing`) or the item it points to.
fn relation(kind: LinkKind, outgoing: bool) -> &'static str {
    match (kind, outgoing) {
        (LinkKind::Same, _) => tr!("Same work as"),
        (LinkKind::FollowUp, true) => tr!("Follows up on"),
        (LinkKind::FollowUp, false) => tr!("Followed up by"),
        (LinkKind::Sibling, _) => tr!("Sibling of"),
        (LinkKind::Twin, _) => tr!("Twin of"),
        (LinkKind::FoundAt, true) => tr!("Found while working on"),
        (LinkKind::FoundAt, false) => tr!("Found while working on this item"),
        (LinkKind::Differs, _) => tr!("Looks alike, is not the same as"),
    }
}
