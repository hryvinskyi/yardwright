//! The rows the store keeps of work items, and what is computed of them.

use async_trait::async_trait;
use std::collections::{BTreeMap, BTreeSet};

use time::OffsetDateTime;
use yw_domain::event::Event;
use yw_domain::ids::{EventId, HoldId, ItemId, MemberId, ProjectId};
use yw_domain::item::{ExternalRef, Hold, ItemState, ItemStatus, Link, Stage};
use yw_domain::label::LabelName;
use yw_domain::review::PrRef;

use super::store::StoreResult;
use crate::item_facts::{ComputedLinks, ReportedPr};
use crate::records::{
    GivenEvidence, ItemFilter, ItemRecord, KeptQa, QueueFilter, QueuePosition, QueuedItem,
    SourceKey,
};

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

/// Work items as their aggregate holds them: the fields, rank, stage, holds and evidence of each,
/// and the links between them.
#[async_trait]
pub trait ItemAggregateRows: Send {
    /// The item of this local id, with its holds in the order they were set and the digests of
    /// the evidence given on it.
    async fn item_state(
        &mut self,
        project: ProjectId,
        id: ItemId,
    ) -> StoreResult<Option<ItemState>>;
    /// Stores what `state` holds over the stored item of its id: its fields, status, rank and
    /// stage, what the last check of its work came to, and its holds — a hold it no longer holds goes,
    /// a new one is added, and one whose kind changed waits for what its kind now names. Its reference, repository, creation, tracker facts
    /// and evidence are left as they are.
    async fn save_item_state(&mut self, project: ProjectId, state: &ItemState) -> StoreResult<()>;
    /// The stage of the item of this id.
    async fn item_stage(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<Stage>>;
    /// Sets the stage of an item.
    async fn set_item_stage(
        &mut self,
        project: ProjectId,
        id: ItemId,
        stage: Stage,
    ) -> StoreResult<()>;
    /// Marks that the item went back to work after its last check, when it had one.
    async fn mark_qa_went_back(&mut self, project: ProjectId, id: ItemId) -> StoreResult<()>;
    /// What the last check of each of these items came to, for those that had one, with the hold it
    /// left while that stands.
    async fn qa_outcomes_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, KeptQa>>;
    /// Every item of the project in queue order (by rank, then id), with its priority and status.
    async fn queue(&mut self, project: ProjectId) -> StoreResult<Vec<QueuedItem>>;
    /// The items holding a hold that waits for `item`, ordered by id, each once.
    async fn items_waiting_for(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<ItemId>>;
    /// The items holding any hold, ordered by id, each once.
    async fn held_items(&mut self, project: ProjectId) -> StoreResult<Vec<ItemId>>;
    /// The hold stored under a source key, with its item.
    async fn hold_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<(ItemId, Hold)>>;
    /// Gives a stored hold its source key; [`StoreError::Duplicate`](super::StoreError::Duplicate)
    /// when another hold of the project has it.
    async fn set_hold_source_key(
        &mut self,
        project: ProjectId,
        hold: HoldId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// This member's active holds with a matching key prefix, newest first.
    async fn keyed_holds_by_member(
        &mut self,
        project: ProjectId,
        member: MemberId,
        prefix: &str,
    ) -> StoreResult<Vec<(ItemId, Hold, String)>>;
    /// The active holds this member made on the item without a source key.
    async fn unkeyed_holds_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<Hold>>;
    /// Stores a link unless one of the same kind between the same two items is stored; a
    /// `differs` link is one link whichever way it was given. Answers whether it was stored.
    async fn insert_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<bool>;
    /// Deletes the stored link of this kind from the one item to the other. One of another kind,
    /// and one the other way round, stay.
    async fn delete_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<()>;
    /// Every link from or to an item, in the order they were stored.
    async fn links_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<Link>>;
    /// Up to `limit` events that name the item, newest first, before the event `before` when one
    /// is given. Read from the index of the items each event names, not from the whole log.
    async fn item_events(
        &mut self,
        project: ProjectId,
        item: ItemId,
        before: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>>;
    /// Up to `limit` items matching `filter`, in queue order (by rank, then id), after the place
    /// `after` when one is given, each with its holds and the digests of its evidence.
    async fn items_in_queue(
        &mut self,
        project: ProjectId,
        filter: &QueueFilter,
        after: Option<&QueuePosition>,
        limit: usize,
    ) -> StoreResult<Vec<ItemState>>;
    /// Every hold of the project with its item: by item id, each item's holds in the order they
    /// were set.
    async fn all_holds(&mut self, project: ProjectId) -> StoreResult<Vec<(ItemId, Hold)>>;
    /// The item an import key was given to.
    async fn item_by_import_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<ItemId>>;
    /// Gives an item the key the scripted write that made it carried;
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when another item of the project has
    /// it.
    async fn set_item_import_key(
        &mut self,
        project: ProjectId,
        id: ItemId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// Gives an item its reference in an outside tracker in place of the one it had;
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when another item of the project has
    /// it.
    async fn set_item_ref(
        &mut self,
        project: ProjectId,
        id: ItemId,
        reference: &ExternalRef,
    ) -> StoreResult<()>;
    /// Keeps evidence given on an item; [`StoreError::Duplicate`](super::StoreError::Duplicate)
    /// when the item already holds evidence of that digest.
    async fn insert_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()>;
    /// Records a person's attestation of evidence already held under the same text digest.
    async fn attest_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()>;
    /// The evidence given on an item, in the order it was given (by time, then as it was kept).
    async fn evidence_given(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenEvidence>>;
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
}
