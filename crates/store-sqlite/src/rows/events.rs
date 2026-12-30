//! The project's append-only event log.
//!
//! An event is stored as its kind's name and its fields: the two halves of the form the domain's
//! serde derive writes (`{"kind": …, "payload": …}`), put back together when it is read.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use serde_json::{Map, Value};
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{EventRows, StoreError, StoreResult};
use yw_app::records::{CompletionRecord, ItemTimes, PrunedEvents};
use yw_domain::event::{Event, EventKind};
use yw_domain::ids::{EventId, ItemId, ProjectId};
use yw_domain::item::ItemStatus;

use crate::SqliteTx;
use crate::codec::{Fields, int, json, name, nanos};
use crate::error::unstorable;
use crate::rows::item_facts::item_ids;

const KIND: &str = "kind";
const PAYLOAD: &str = "payload";

/// The kind's name and its fields as JSON text.
fn split(kind: &EventKind) -> StoreResult<(String, String)> {
    let value = serde_json::to_value(kind).map_err(|error| StoreError::Backend(Box::new(error)))?;
    match (value.get(KIND), value.get(PAYLOAD)) {
        (Some(Value::String(name)), Some(payload)) => Ok((name.clone(), json(payload)?)),
        _ => Err(unstorable("an event without a kind and a payload")),
    }
}

pub(super) fn event(row: &SqliteRow) -> StoreResult<Event> {
    let f = Fields::of(row, "events");
    let payload: Value = f.json(PAYLOAD)?;
    let mut whole = Map::new();
    whole.insert(KIND.to_owned(), Value::String(f.text(KIND)?));
    whole.insert(PAYLOAD.to_owned(), payload);
    let kind =
        serde_json::from_value(Value::Object(whole)).map_err(|error| f.bad(PAYLOAD, error))?;
    Ok(Event {
        id: EventId(f.number("id")?),
        project: ProjectId(f.number("project_id")?),
        at: f.time("at")?,
        kind,
    })
}

#[async_trait]
impl EventRows for SqliteTx {
    async fn append_event(
        &mut self,
        project: ProjectId,
        at: OffsetDateTime,
        kind: &EventKind,
    ) -> StoreResult<EventId> {
        let (name, payload) = split(kind)?;
        let project = int(project.get())?;
        let statement = sqlx::query(
            "INSERT INTO events (project_id, kind, payload, at, kept) VALUES (?1, ?2, ?3, ?4, ?5) \
             RETURNING id",
        )
        .bind(project)
        .bind(name)
        .bind(payload)
        .bind(nanos(at)?)
        .bind(i64::from(kind.kept()));
        let row = self.one(statement).await?;
        let id = EventId(Fields::of(&row, "events").number("id")?);
        self.index_event(project, id, kind).await?;
        Ok(id)
    }

    async fn events_after(
        &mut self,
        project: ProjectId,
        after: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>> {
        let statement = sqlx::query(
            "SELECT id, project_id, kind, payload, at FROM events \
             WHERE project_id = ?1 AND (?2 IS NULL OR id > ?2) ORDER BY id LIMIT ?3",
        )
        .bind(int(project.get())?)
        .bind(after.map(|id| int(id.get())).transpose()?)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX));
        self.all(statement).await?.iter().map(event).collect()
    }

    async fn latest_event(&mut self, project: ProjectId) -> StoreResult<Option<EventId>> {
        let statement = sqlx::query("SELECT MAX(id) AS id FROM events WHERE project_id = ?1")
            .bind(int(project.get())?);
        let row = self.one(statement).await?;
        Ok(Fields::of(&row, "events").opt_number("id")?.map(EventId))
    }

    async fn delete_events_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<PrunedEvents> {
        let project = int(project.get())?;
        let before = nanos(before)?;
        let row = self
            .one(
                sqlx::query(
                    "SELECT COUNT(*) AS count, MAX(id) AS through FROM events \
                     WHERE project_id = ?1 AND kept = 0 AND at < ?2",
                )
                .bind(project)
                .bind(before),
            )
            .await?;
        let f = Fields::of(&row, "events");
        let count = f.number("count")?;
        let through = f.opt_number("through")?.map(EventId);
        let Some(newest) = through else {
            return Ok(PrunedEvents { count, through });
        };
        self.run(
            sqlx::query(
                "DELETE FROM event_items WHERE project_id = ?1 AND event_id IN \
                 (SELECT id FROM events WHERE project_id = ?1 AND kept = 0 AND at < ?2)",
            )
            .bind(project)
            .bind(before),
        )
        .await?;
        self.run(
            sqlx::query("DELETE FROM events WHERE project_id = ?1 AND kept = 0 AND at < ?2")
                .bind(project)
                .bind(before),
        )
        .await?;
        self.run(
            sqlx::query(
                "INSERT INTO events_pruned (project_id, through) VALUES (?1, ?2) \
                 ON CONFLICT (project_id) DO UPDATE SET through = MAX(through, excluded.through)",
            )
            .bind(project)
            .bind(int(newest.get())?),
        )
        .await?;
        Ok(PrunedEvents { count, through })
    }

    async fn events_pruned_through(&mut self, project: ProjectId) -> StoreResult<Option<EventId>> {
        let statement = sqlx::query("SELECT through FROM events_pruned WHERE project_id = ?1")
            .bind(int(project.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Ok(EventId(Fields::of(row, "events_pruned").number("through")?)))
            .transpose()
    }

    async fn item_times(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, ItemTimes>> {
        let statement = sqlx::query(
            "SELECT n.item_id, max(e.at) AS changed_at, \
              max(CASE WHEN e.kind IN (?3, ?4, ?5) THEN e.at END) AS completed_at \
             FROM event_items n JOIN events e ON e.id = n.event_id \
             WHERE n.project_id = ?1 AND n.item_id IN (SELECT value FROM json_each(?2)) \
              AND e.kept = 1 \
             GROUP BY n.item_id",
        )
        .bind(int(project.get())?)
        .bind(item_ids(items)?)
        .bind(EventKind::COMPLETION_NAMES[0])
        .bind(EventKind::COMPLETION_NAMES[1])
        .bind(EventKind::COMPLETION_NAMES[2]);
        let rows = self.all(statement).await?;
        let times = rows.iter().map(|row| {
            let f = Fields::of(row, "events");
            let last = ItemTimes {
                changed_at: f.time("changed_at")?,
                completed_at: f.opt_time("completed_at")?,
            };
            Ok((ItemId(f.number("item_id")?), last))
        });
        times.collect()
    }

    async fn completions_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
        limit: usize,
    ) -> StoreResult<Vec<CompletionRecord>> {
        let statement = sqlx::query(
            "SELECT id, project_id, kind, payload, at FROM events \
             WHERE project_id = ?1 AND kind = ?2 AND at >= ?3 \
             UNION ALL \
             SELECT id, project_id, kind, payload, at FROM events \
             WHERE project_id = ?1 AND kind = ?5 AND at >= ?3 \
             UNION ALL \
             SELECT id, project_id, kind, payload, at FROM events \
             WHERE project_id = ?1 AND kind = ?6 AND at >= ?3 \
             ORDER BY at DESC, id DESC LIMIT ?4",
        )
        .bind(int(project.get())?)
        .bind(EventKind::COMPLETION_NAMES[0])
        .bind(nanos(since)?)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .bind(EventKind::COMPLETION_NAMES[1])
        .bind(EventKind::COMPLETION_NAMES[2]);
        self.all(statement)
            .await?
            .iter()
            .map(|row| completion(event(row)?))
            .collect()
    }

    async fn completions_left_to_a_person(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<CompletionRecord>> {
        let statement = sqlx::query(
            "SELECT e.id, e.project_id, e.kind, e.payload, e.at FROM item_qa q \
             JOIN item_holds h ON h.project_id = q.project_id AND h.item_id = q.item_id \
              AND h.id = q.qa_hold \
             JOIN items i ON i.project_id = q.project_id AND i.id = q.item_id AND i.status = ?3 \
             JOIN events e ON e.id = ( \
              SELECT max(c.id) FROM event_items x JOIN events c ON c.id = x.event_id \
              WHERE x.project_id = q.project_id AND x.item_id = q.item_id \
              AND c.kind IN (SELECT value FROM json_each(?2))) \
             WHERE q.project_id = ?1 ORDER BY e.at DESC, e.id DESC",
        )
        .bind(int(project.get())?)
        .bind(json(&EventKind::COMPLETION_NAMES)?)
        .bind(name(&ItemStatus::Done)?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| completion(event(row)?))
            .collect()
    }

    async fn events_of_kinds(
        &mut self,
        project: ProjectId,
        names: &[&str],
        (from, to): (OffsetDateTime, OffsetDateTime),
        after: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>> {
        let statement = sqlx::query(
            "SELECT e.id, e.project_id, e.kind, e.payload, e.at \
             FROM json_each(?2) k JOIN events e INDEXED BY events_by_kind_and_time \
               ON e.project_id = ?1 AND e.kind = k.value AND e.at >= ?3 AND e.at < ?4 \
             WHERE ?5 IS NULL OR e.id > ?5 \
             ORDER BY e.id LIMIT ?6",
        )
        .bind(int(project.get())?)
        .bind(json(names)?)
        .bind(nanos(from)?)
        .bind(nanos(to)?)
        .bind(after.map(|id| int(id.get())).transpose()?)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX));
        self.all(statement).await?.iter().map(event).collect()
    }
}

impl SqliteTx {
    /// Records each item an event names, so the item's history finds it, and so do its followers
    /// when it is news to them.
    pub(super) async fn index_event(
        &mut self,
        project: i64,
        id: EventId,
        kind: &EventKind,
    ) -> StoreResult<()> {
        let items = kind
            .items()
            .iter()
            .map(|item| int(item.get()))
            .collect::<StoreResult<Vec<i64>>>()?;
        if items.is_empty() {
            return Ok(());
        }
        self.run(
            sqlx::query(
                "INSERT OR IGNORE INTO event_items (project_id, item_id, event_id, news, done_by) \
                 SELECT ?1, value, ?2, ?4, ?5 FROM json_each(?3)",
            )
            .bind(project)
            .bind(int(id.get())?)
            .bind(json(&items)?)
            .bind(kind.is_news())
            .bind(kind.done_by().map(|by| int(by.get())).transpose()?),
        )
        .await?;
        Ok(())
    }
}

/// The completion an event stored under a completion's name records.
fn completion(event: Event) -> StoreResult<CompletionRecord> {
    let Some((item, member)) = event.kind.completion() else {
        return Err(StoreError::Corrupt {
            what: format!(
                "event {} is stored as a completion but is not one",
                event.id
            ),
        });
    };
    Ok(CompletionRecord {
        item,
        member,
        at: event.at,
    })
}
