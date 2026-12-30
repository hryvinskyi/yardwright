//! Who follows an item, and the news that reach them.

use std::collections::BTreeSet;

use yw_domain::event::Event;
use yw_domain::ids::{EventId, ItemId};

/// Why a member begins to follow an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowedBy {
    /// They asked to.
    Hand,
    /// They made it, took it or wrote on it. This never brings back a follow they ended.
    Deed,
}

/// Which news of a member is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhichNews {
    /// All of it.
    All,
    /// What they have not read.
    Unread,
    /// What these events are, read or not. One that is no news of theirs is left out.
    These(BTreeSet<EventId>),
}

/// An event of an item that a member follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredNews {
    /// The event.
    pub event: Event,
    /// The item they follow; of two that the event names, the one it is about first.
    pub item: ItemId,
    /// Whether they read it.
    pub read: bool,
}
