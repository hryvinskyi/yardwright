//! What is read about items from what the store was told of them: their events, their pull requests,
//! when each last changed, their labels and what is computed of their work.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_app::item_facts::{ComputedLinks, PULL_REQUEST_EVENTS, ReportedPr, pull_requests};
use yw_app::ports::{ItemFacts, StoreResult};
use yw_domain::event::{Event, EventKind};
use yw_domain::ids::{EventId, ItemId, ProjectId};
use yw_domain::label::LabelName;
use yw_domain::review::PrRef;

use crate::SqliteTx;
use crate::codec::{Fields, int, json};
use crate::rows::events::event;

#[async_trait]
impl ItemFacts for SqliteTx {
    async fn item_events(
        &mut self,
        project: ProjectId,
        item: ItemId,
        before: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>> {
        let statement = sqlx::query(
            "SELECT e.id, e.project_id, e.kind, e.payload, e.at \
             FROM event_items x JOIN events e ON e.id = x.event_id \
             WHERE x.project_id = ?1 AND x.item_id = ?2 AND (?3 IS NULL OR x.event_id < ?3) \
             ORDER BY x.event_id DESC LIMIT ?4",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(before.map(|id| int(id.get())).transpose()?)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX));
        self.all(statement).await?.iter().map(event).collect()
    }

    async fn pull_requests_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, Vec<ReportedPr>>> {
        let statement = sqlx::query(
            "SELECT x.item_id, e.id, e.project_id, e.kind, e.payload, e.at \
             FROM event_items x JOIN events e ON e.id = x.event_id \
             WHERE x.project_id = ?1 AND x.item_id IN (SELECT value FROM json_each(?2)) \
             AND e.kind IN (SELECT value FROM json_each(?3)) ORDER BY x.event_id",
        )
        .bind(int(project.get())?)
        .bind(item_ids(items)?)
        .bind(json(&PULL_REQUEST_EVENTS)?);
        let mut kinds: BTreeMap<ItemId, Vec<EventKind>> = BTreeMap::new();
        for row in &self.all(statement).await? {
            let item = ItemId(Fields::of(row, "event_items").number("item_id")?);
            kinds.entry(item).or_default().push(event(row)?.kind);
        }
        Ok(kinds
            .into_iter()
            .map(|(item, kinds)| (item, pull_requests(&kinds)))
            .filter(|(_, reported)| !reported.is_empty())
            .collect())
    }

    async fn last_changes_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, OffsetDateTime>> {
        let statement = sqlx::query(
            "SELECT i.value AS item_id, (SELECT e.at FROM event_items x \
             JOIN events e ON e.id = x.event_id \
             WHERE x.project_id = ?1 AND x.item_id = i.value AND e.kept = 1 \
             ORDER BY x.event_id DESC LIMIT 1) AS at FROM json_each(?2) i",
        )
        .bind(int(project.get())?)
        .bind(item_ids(items)?);
        let mut changes = BTreeMap::new();
        for row in &self.all(statement).await? {
            let fields = Fields::of(row, "event_items");
            if let Some(at) = fields.opt_time("at")? {
                changes.insert(ItemId(fields.number("item_id")?), at);
            }
        }
        Ok(changes)
    }

    async fn labels_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, BTreeSet<LabelName>>> {
        let statement = sqlx::query(
            "SELECT item_id, label FROM item_labels \
             WHERE project_id = ?1 AND item_id IN (SELECT value FROM json_each(?2))",
        )
        .bind(int(project.get())?)
        .bind(item_ids(items)?);
        let mut labels: BTreeMap<ItemId, BTreeSet<LabelName>> = BTreeMap::new();
        for row in &self.all(statement).await? {
            let f = Fields::of(row, "item_labels");
            let of = labels.entry(ItemId(f.number("item_id")?)).or_default();
            of.insert(f.parse("label", LabelName::parse)?);
        }
        Ok(labels)
    }

    async fn is_an_items_pull(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<bool> {
        let statement = sqlx::query(
            "SELECT id, project_id, kind, payload, at FROM events \
             WHERE project_id = ?1 AND kind IN (SELECT value FROM json_each(?2)) \
             AND instr(payload, ?3) > 0",
        )
        .bind(int(project.get())?)
        .bind(json(&PULL_REQUEST_EVENTS)?)
        .bind(json(pr)?);
        let mut named = BTreeSet::new();
        for row in &self.all(statement).await? {
            named.extend(event(row)?.kind.items());
        }
        let reported = self.pull_requests_of(project, &named).await?;
        Ok(reported.values().flatten().any(|pull| pull.pr == *pr))
    }

    async fn computed_links(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<ComputedLinks> {
        let pull_requests = self
            .pull_requests_of(project, &BTreeSet::from([item]))
            .await?
            .remove(&item)
            .unwrap_or_default();
        Ok(ComputedLinks {
            pull_requests,
            footprints: self.footprints_of(project, item).await?,
        })
    }
}

/// The ids of these items as a statement takes a list of them.
pub(super) fn item_ids(items: &BTreeSet<ItemId>) -> StoreResult<String> {
    let ids = items.iter().map(|id| int(id.get()));
    json(&ids.collect::<StoreResult<Vec<i64>>>()?)
}
