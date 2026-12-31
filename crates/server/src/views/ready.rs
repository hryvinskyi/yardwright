//! The ready list, and why each open item left out of it is not ready.

use serde::Serialize;

use yw_app::use_cases::{ExcludedEntry, NamedNotReady, ReadyEntry, ReadyView as ReadyList};
use yw_domain::area::QualifiedArea;
use yw_domain::handle::Handle;

use crate::views::{ItemNameView, ItemView};

/// An item of the ready list.
#[derive(Debug, Serialize)]
pub struct ReadyItemView {
    /// The item.
    pub item: ItemView,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// The member whose claim on it went stale, when one did.
    pub stale_holder: Option<Handle>,
}

/// Why an open item is not ready, tagged by `reason`.
#[derive(Debug, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum NotReadyView {
    /// A member's live claim holds it.
    Claimed {
        /// The holder.
        holder: Handle,
    },
    /// It is held until something happens or someone decides.
    Held {
        /// What each hold says, in the order they were set.
        holds: Vec<String>,
    },
    /// Items it waits for are neither done nor closed.
    BlockedBy {
        /// Those items.
        items: Vec<ItemNameView>,
    },
    /// An area of its hint is held by another member's live claim.
    AreaHeld {
        /// The area.
        area: QualifiedArea,
        /// The holder.
        holder: Handle,
        /// The holder's item.
        item: ItemNameView,
    },
}

impl NotReadyView {
    /// The view of a reason.
    pub fn of(reason: NamedNotReady) -> Self {
        match reason {
            NamedNotReady::Claimed { holder } => Self::Claimed { holder },
            NamedNotReady::Held { holds } => Self::Held {
                holds: holds
                    .into_iter()
                    .map(|hold| hold.text.as_str().to_owned())
                    .collect(),
            },
            NamedNotReady::BlockedBy { items } => Self::BlockedBy {
                items: items.into_iter().map(ItemNameView::of).collect(),
            },
            NamedNotReady::AreaHeld { area, holder, item } => Self::AreaHeld {
                area,
                holder,
                item: ItemNameView::of(item),
            },
        }
    }
}

/// An open item left out of the ready list.
#[derive(Debug, Serialize)]
pub struct ExcludedItemView {
    /// The item.
    pub item: ItemView,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// Every reason why it is not ready.
    pub reasons: Vec<NotReadyView>,
}

/// The ready list and the open items left out of it.
#[derive(Debug, Serialize)]
pub struct ReadyView {
    /// The items the caller can pick up, soonest first.
    pub ready: Vec<ReadyItemView>,
    /// The open items that are not ready, in the same order.
    pub excluded: Vec<ExcludedItemView>,
}

impl ReadyView {
    /// The view of a ready list.
    pub fn of(list: ReadyList) -> Self {
        Self {
            ready: list
                .ready
                .into_iter()
                .map(|entry: ReadyEntry| ReadyItemView {
                    item: ItemView::of(entry.item),
                    link: entry.link,
                    stale_holder: entry.stale_holder,
                })
                .collect(),
            excluded: list
                .excluded
                .into_iter()
                .map(|entry: ExcludedEntry| ExcludedItemView {
                    item: ItemView::of(entry.item),
                    link: entry.link,
                    reasons: entry.reasons.into_iter().map(NotReadyView::of).collect(),
                })
                .collect(),
        }
    }
}
