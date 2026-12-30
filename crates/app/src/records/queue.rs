//! The items of a project in the order they are worked on.

use std::collections::BTreeSet;

use yw_domain::ids::{ItemId, MemberId};
use yw_domain::item::{ItemStatus, ModuleName, Priority, Rank, Severity, Stage};
use yw_domain::label::LabelFilter;

use super::PublishedFilter;

/// A place in a project's queue: items are read by rank, then by id, so an item sharing a rank
/// with another still has a place of its own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QueuePosition {
    /// The rank.
    pub rank: Rank,
    /// The item.
    pub id: ItemId,
}

/// Which items to read in queue order. Every filter given must match; an empty set of stages
/// matches every stage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueFilter {
    /// Only items at one of these stages.
    pub stages: BTreeSet<Stage>,
    /// Only items of this module.
    pub module: Option<ModuleName>,
    /// Only items of this severity.
    pub severity: Option<Severity>,
    /// Only items this member holds a claim on, live or stale.
    pub holder: Option<MemberId>,
    /// Only items that hold a hold (`true`) or hold none (`false`).
    pub held: Option<bool>,
    /// Only items whose reference names an issue yw writes to, or only the others.
    pub published: Option<PublishedFilter>,
    /// Only items that are part of this one.
    pub parent: Option<ItemId>,
    /// Only items told apart by their labels.
    pub labels: Option<LabelFilter>,
}

/// An item's place in its project's queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedItem {
    /// The item.
    pub id: ItemId,
    /// Its place.
    pub rank: Rank,
    /// How soon it should be done.
    pub priority: Priority,
    /// Its claim state.
    pub status: ItemStatus,
}
