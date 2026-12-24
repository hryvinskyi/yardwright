//! The links of an item as the page lists them: the other item and how it relates to this one,
//! worded for the direction the link was recorded in.

use serde::Serialize;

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
}

impl LinkRow {
    /// The row of `link` on the item `of`: the link is outgoing when it was recorded on `of`,
    /// incoming when it points to it.
    pub fn of(link: &Link, of: ItemId, links: &LinkContext) -> Self {
        let outgoing = link.from == of;
        let other = if outgoing { link.to } else { link.from };
        Self {
            relation: relation(link.kind, outgoing),
            other: TicketView::of_item(other, links),
        }
    }
}

/// How a link of this kind reads before the other item's name, for the item it was recorded on
/// (`outgoing`) or the item it points to.
const fn relation(kind: LinkKind, outgoing: bool) -> &'static str {
    match (kind, outgoing) {
        (LinkKind::Same, _) => "Same work as",
        (LinkKind::FollowUp, true) => "Follows up on",
        (LinkKind::FollowUp, false) => "Followed up by",
        (LinkKind::Sibling, _) => "Sibling of",
        (LinkKind::Twin, _) => "Twin of",
        (LinkKind::FoundAt, true) => "Found while working on",
        (LinkKind::FoundAt, false) => "Found while working on this item",
        (LinkKind::Differs, _) => "Looks alike, is not the same as",
    }
}
