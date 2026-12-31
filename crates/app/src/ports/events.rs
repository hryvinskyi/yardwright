//! The rows the store keeps of what happened: the event log of each project.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::event::{Event, EventKind};
use yw_domain::ids::{EventId, ItemId, ProjectId};

use super::store::StoreResult;
use crate::records::{CompletionRecord, ItemTimes, PrunedEvents};

/// The project's append-only event log.
#[async_trait]
pub trait EventRows: Send {
    /// Appends an event; its id is larger than every id the project's log had.
    async fn append_event(
        &mut self,
        project: ProjectId,
        at: OffsetDateTime,
        kind: &EventKind,
    ) -> StoreResult<EventId>;
    /// Up to `limit` events after `after` (from the first when `None`), oldest first.
    async fn events_after(
        &mut self,
        project: ProjectId,
        after: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>>;
    /// The id of the newest event.
    async fn latest_event(&mut self, project: ProjectId) -> StoreResult<Option<EventId>>;
    /// Removes the project's events appended before `before` that the retention does not keep
    /// ([`EventKind::kept`]) and remembers the newest id among those removed as the point a
    /// reader's cursor must not be behind; answers how many went.
    async fn delete_events_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<PrunedEvents>;
    /// The newest id removed from the project's log, `None` while nothing was ever removed.
    async fn events_pruned_through(&mut self, project: ProjectId) -> StoreResult<Option<EventId>>;
    /// When each of these items was last changed and last completed, by the events the log keeps for
    /// good ([`EventKind::kept`]). An item it keeps none of is left out.
    async fn item_times(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, ItemTimes>>;
    /// Up to `limit` completions the log records at or after `since`, newest first (by time, then
    /// by position in the log).
    async fn completions_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
        limit: usize,
    ) -> StoreResult<Vec<CompletionRecord>>;
    /// The last completion of each done item whose last check left a hold that still stands, newest
    /// first (by time, then by position in the log).
    async fn completions_left_to_a_person(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<CompletionRecord>>;
    /// Up to `limit` events of the kinds named (by [`EventKind::name`]) appended at or after
    /// `from` and before `to`, after the event `after` when one is given, in log order: read page
    /// by page, the last event of a page being the next page's `after`. The cost follows how many
    /// such events there are, not the length of the log.
    async fn events_of_kinds(
        &mut self,
        project: ProjectId,
        names: &[&str],
        window: (OffsetDateTime, OffsetDateTime),
        after: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>>;
}
