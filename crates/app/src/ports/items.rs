//! The rows the store keeps of work items, and what is computed of them.

use async_trait::async_trait;
use std::collections::{BTreeMap, BTreeSet};

use time::OffsetDateTime;
use yw_domain::event::Event;
use yw_domain::ids::{EventId, ItemId, ProjectId};
use yw_domain::item::{ExternalRef, ItemStatus};
use yw_domain::label::LabelName;
use yw_domain::review::PrRef;

use super::store::StoreResult;
use crate::item_facts::{ComputedLinks, ReportedPr};
use crate::records::{ItemFilter, ItemRecord};

/// Work items.
#[async_trait]
pub trait ItemRows: Send {
    /// Stores a new item, placed after every item the project has, at the stage its status goes
    /// with.
    async fn insert_item(&mut self, project: ProjectId, item: &ItemRecord) -> StoreResult<()>;
    /// The item of this local id.
    async fn item(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<ItemRecord>>;
    /// The item of this reference.
    async fn item_by_ref(
        &mut self,
        project: ProjectId,
        reference: &ExternalRef,
    ) -> StoreResult<Option<ItemRecord>>;
    /// The items of these ids, ordered by id; an id the project has no item of is left out.
    async fn items_of(
        &mut self,
        project: ProjectId,
        ids: &BTreeSet<ItemId>,
    ) -> StoreResult<Vec<ItemRecord>>;
    /// The items matching every filter given, ordered by id.
    async fn items(
        &mut self,
        project: ProjectId,
        filter: &ItemFilter,
    ) -> StoreResult<Vec<ItemRecord>>;
    /// The ids of up to `limit` items after `after`, or of the first ones without it, in order.
    async fn item_ids_after(
        &mut self,
        project: ProjectId,
        after: Option<ItemId>,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>>;
    /// How many items the project has, whatever their status.
    async fn count_items(&mut self, project: ProjectId) -> StoreResult<u64>;
    /// Sets an item's status.
    async fn set_item_status(
        &mut self,
        project: ProjectId,
        id: ItemId,
        status: ItemStatus,
    ) -> StoreResult<()>;
    /// Replaces the facts of a stored item an importer supplies — title, hint, priority, tracker
    /// state, whether the tracker closed it, and its source — leaving its reference, status,
    /// repository and creation as they are.
    async fn update_item(&mut self, project: ProjectId, item: &ItemRecord) -> StoreResult<()>;
}

/// What yw computes about an item from what the store was told of it. Each store answers from
/// what it holds; nothing of it is stored on the item.
#[async_trait]
pub trait ItemFacts: Send {
    /// The pull requests of each of these items as the events that name it report them
    /// ([`crate::item_facts::pull_requests`] over its events of the kinds
    /// [`crate::item_facts::PULL_REQUEST_EVENTS`] names, oldest first), for those that have any.
    async fn pull_requests_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, Vec<ReportedPr>>>;
    /// When each of these items last changed: the time of the newest event that names it among those
    /// kept for good ([`EventKind::kept`](yw_domain::event::EventKind::kept)), for those that have one.
    async fn last_changes_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, OffsetDateTime>>;
    /// The labels of each of these items, for those that have any.
    async fn labels_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, BTreeSet<LabelName>>>;
    /// Whether `pr` is a pull request of one of the project's items, as
    /// [`pull_requests_of`](Self::pull_requests_of) reads them.
    async fn is_an_items_pull(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<bool>;
    /// The item's pull requests, as [`pull_requests_of`](Self::pull_requests_of) reads them, and the
    /// footprints of its claim's branches, ordered by repository.
    async fn computed_links(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<ComputedLinks>;
    /// Up to `limit` events that name the item, newest first, before the event `before` when one
    /// is given. Read from the index of the items each event names, not from the whole log.
    async fn item_events(
        &mut self,
        project: ProjectId,
        item: ItemId,
        before: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>>;
}
