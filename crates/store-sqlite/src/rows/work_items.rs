//! Work items as their aggregate holds them: fields, rank, stage and holds, the notes, links,
//! evidence and history written on them, and what is computed about them.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::item_facts::{ComputedLinks, PULL_REQUEST_EVENTS, pull_requests};
use yw_app::ports::{ItemAggregateRows, ItemFacts, StoreError, StoreResult};
use yw_app::records::{
    GivenEvidence, QueueFilter, QueuePosition, QueuedItem, SourceKey, StoredNote,
};
use yw_domain::event::Event;
use yw_domain::ids::{EventId, HoldId, ItemId, MemberId, NoteId, ProjectId};
use yw_domain::item::{
    Evidence, EvidenceDigest, ExternalRef, Hold, HoldText, ItemState, Link, LinkKind, Note,
    NoteText, Priority, Rank, Stage,
};
use yw_domain::member::ExternalLogin;

use crate::SqliteTx;
use crate::codec::{Fields, int, json, name, nanos};
use crate::rows::events::event;
use crate::rows::items::{QUEUE, STATE, state};

fn hold(row: &SqliteRow) -> StoreResult<Hold> {
    let f = Fields::of(row, "item_holds");
    Ok(Hold {
        id: HoldId(f.number("id")?),
        kind: f.json("kind")?,
        text: f.parse("text", HoldText::parse)?,
        set_by: MemberId(f.number("set_by")?),
        set_at: f.time("set_at")?,
    })
}

fn given(row: &SqliteRow) -> StoreResult<GivenEvidence> {
    let f = Fields::of(row, "item_evidence");
    Ok(GivenEvidence {
        item: ItemId(f.number("item_id")?),
        by: MemberId(f.number("author")?),
        at: f.time("at")?,
        text: f.parse("text", Evidence::parse)?,
        digest: f.parse("hash", EvidenceDigest::parse)?,
    })
}

fn note(row: &SqliteRow) -> StoreResult<Note> {
    let f = Fields::of(row, "item_notes");
    Ok(Note {
        id: NoteId(f.number("id")?),
        item: ItemId(f.number("item_id")?),
        text: f.parse("text", NoteText::parse)?,
        by: MemberId(f.number("author")?),
        at: f.time("at")?,
        publish: f.flag("published")?,
        tracker_author: f.opt_parse("tracker_author", ExternalLogin::parse)?,
    })
}

fn link(row: &SqliteRow) -> StoreResult<Link> {
    let f = Fields::of(row, "item_links");
    Ok(Link {
        from: ItemId(f.number("from_id")?),
        to: ItemId(f.number("to_id")?),
        kind: f.parse("kind", LinkKind::parse)?,
        by: MemberId(f.number("by")?),
        at: f.time("at")?,
    })
}

/// The columns a note is read from.
macro_rules! note_columns {
    () => {
        "id, item_id, author, at, text, published, tracker_author"
    };
}

/// The columns a link is read from.
macro_rules! link_columns {
    () => {
        "from_id, to_id, kind, by, at"
    };
}

impl SqliteTx {
    /// The holds of an item, in the order they were set.
    async fn holds_of(&mut self, project: i64, item: i64) -> StoreResult<Vec<Hold>> {
        let statement = sqlx::query(
            "SELECT id, kind, text, set_by, set_at FROM item_holds \
             WHERE project_id = ?1 AND item_id = ?2 ORDER BY set_at, id",
        )
        .bind(project)
        .bind(item);
        self.all(statement).await?.iter().map(hold).collect()
    }

    /// The digests of the evidence given on an item.
    async fn evidence_of(
        &mut self,
        project: i64,
        item: i64,
    ) -> StoreResult<BTreeSet<EvidenceDigest>> {
        let statement =
            sqlx::query("SELECT hash FROM item_evidence WHERE project_id = ?1 AND item_id = ?2")
                .bind(project)
                .bind(item);
        self.all(statement)
            .await?
            .iter()
            .map(|row| Fields::of(row, "item_evidence").parse("hash", EvidenceDigest::parse))
            .collect()
    }
}

#[async_trait]
impl ItemAggregateRows for SqliteTx {
    async fn item_state(
        &mut self,
        project: ProjectId,
        id: ItemId,
    ) -> StoreResult<Option<ItemState>> {
        let (project, id) = (int(project.get())?, int(id.get())?);
        let statement = sqlx::query(STATE).bind(project).bind(id);
        let Some(row) = self.optional(statement).await? else {
            return Ok(None);
        };
        let holds = self.holds_of(project, id).await?;
        let evidence = self.evidence_of(project, id).await?;
        state(&row, holds, evidence).map(Some)
    }

    async fn save_item_state(&mut self, project: ProjectId, item: &ItemState) -> StoreResult<()> {
        let (project, id) = (int(project.get())?, int(item.id.get())?);
        self.run(
            sqlx::query(
                "UPDATE items SET title = ?3, status = ?4, areas_hint = ?5, priority = ?6, \
                 severity = ?7, module = ?8, environment = ?9, work_type = ?10, summary = ?11, \
                 rank = ?12, stage = ?13, parent = ?14 WHERE project_id = ?1 AND id = ?2",
            )
            .bind(project)
            .bind(id)
            .bind(item.title.as_str().to_owned())
            .bind(name(&item.status)?)
            .bind(json(&item.areas_hint)?)
            .bind(i64::from(item.priority.get()))
            .bind(item.severity.as_ref().map(ToString::to_string))
            .bind(item.module.as_ref().map(|m| m.as_str().to_owned()))
            .bind(item.environment.as_ref().map(|e| e.as_str().to_owned()))
            .bind(item.work_type.as_ref().map(|w| w.as_str().to_owned()))
            .bind(item.summary.as_str().to_owned())
            .bind(item.rank.as_str().to_owned())
            .bind(item.stage.as_str())
            .bind(item.parent.map(|parent| int(parent.get())).transpose()?),
        )
        .await?;
        let kept = item
            .holds
            .iter()
            .map(|hold| int(hold.id.get()))
            .collect::<StoreResult<Vec<i64>>>()?;
        self.run(
            sqlx::query(
                "DELETE FROM item_holds WHERE project_id = ?1 AND item_id = ?2 \
                 AND id NOT IN (SELECT value FROM json_each(?3))",
            )
            .bind(project)
            .bind(id)
            .bind(json(&kept)?),
        )
        .await?;
        for hold in &item.holds {
            self.run(
                sqlx::query(
                    "INSERT INTO item_holds (project_id, id, item_id, kind, text, set_by, set_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                     ON CONFLICT (project_id, id) DO UPDATE SET kind = excluded.kind",
                )
                .bind(project)
                .bind(int(hold.id.get())?)
                .bind(id)
                .bind(json(&hold.kind)?)
                .bind(hold.text.as_str().to_owned())
                .bind(int(hold.set_by.get())?)
                .bind(nanos(hold.set_at)?),
            )
            .await?;
        }
        Ok(())
    }

    async fn item_stage(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<Stage>> {
        let statement = sqlx::query("SELECT stage FROM items WHERE project_id = ?1 AND id = ?2")
            .bind(int(project.get())?)
            .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Fields::of(row, "items").parse("stage", Stage::parse))
            .transpose()
    }

    async fn set_item_stage(
        &mut self,
        project: ProjectId,
        id: ItemId,
        stage: Stage,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query("UPDATE items SET stage = ?3 WHERE project_id = ?1 AND id = ?2")
                .bind(int(project.get())?)
                .bind(int(id.get())?)
                .bind(stage.as_str()),
        )
        .await?;
        Ok(())
    }

    async fn queue(&mut self, project: ProjectId) -> StoreResult<Vec<QueuedItem>> {
        let statement = sqlx::query(
            "SELECT id, rank, priority, status FROM items WHERE project_id = ?1 ORDER BY rank, id",
        )
        .bind(int(project.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "items");
                Ok(QueuedItem {
                    id: ItemId(f.number("id")?),
                    rank: f.parse("rank", Rank::parse)?,
                    priority: {
                        let number = u8::try_from(f.int("priority")?)
                            .map_err(|_| f.bad("priority", "not a priority"))?;
                        Priority::new(number).map_err(|error| f.bad("priority", error))?
                    },
                    status: f.named("status")?,
                })
            })
            .collect()
    }

    async fn items_waiting_for(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<ItemId>> {
        let statement = sqlx::query(
            "SELECT DISTINCT item_id FROM item_holds INDEXED BY item_holds_by_awaited \
             WHERE project_id = ?1 AND waits_for = ?2 ORDER BY item_id",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        ids(self.all(statement).await?)
    }

    async fn held_items(&mut self, project: ProjectId) -> StoreResult<Vec<ItemId>> {
        let statement = sqlx::query(
            "SELECT DISTINCT item_id FROM item_holds WHERE project_id = ?1 ORDER BY item_id",
        )
        .bind(int(project.get())?);
        ids(self.all(statement).await?)
    }

    async fn hold_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<(ItemId, Hold)>> {
        let statement = sqlx::query(
            "SELECT id, item_id, kind, text, set_by, set_at FROM item_holds \
             WHERE project_id = ?1 AND source_key = ?2",
        )
        .bind(int(project.get())?)
        .bind(key.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| {
                let item = ItemId(Fields::of(row, "item_holds").number("item_id")?);
                Ok((item, hold(row)?))
            })
            .transpose()
    }

    async fn set_hold_source_key(
        &mut self,
        project: ProjectId,
        hold: HoldId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query("UPDATE item_holds SET source_key = ?3 WHERE project_id = ?1 AND id = ?2")
                .bind(int(project.get())?)
                .bind(int(hold.get())?)
                .bind(key.as_str().to_owned()),
        )
        .await?;
        Ok(())
    }

    async fn keyed_holds_by_member(
        &mut self,
        project: ProjectId,
        member: MemberId,
        prefix: &str,
    ) -> StoreResult<Vec<(ItemId, Hold, String)>> {
        let statement = sqlx::query(
            "SELECT id, item_id, kind, text, set_by, set_at, source_key FROM item_holds
             WHERE project_id = ?1 AND set_by = ?2 AND source_key IS NOT NULL
             AND substr(source_key, 1, length(?3)) = ?3 ORDER BY set_at DESC, id DESC",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(prefix);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let fields = Fields::of(row, "item_holds");
                Ok((
                    ItemId(fields.number("item_id")?),
                    hold(row)?,
                    fields.text("source_key")?,
                ))
            })
            .collect()
    }

    async fn unkeyed_holds_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<Hold>> {
        let statement = sqlx::query(
            "SELECT id, kind, text, set_by, set_at FROM item_holds \
             WHERE project_id = ?1 AND item_id = ?2 AND set_by = ?3 AND source_key IS NULL",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(hold).collect()
    }

    async fn insert_note(
        &mut self,
        project: ProjectId,
        note: &Note,
        key: Option<&SourceKey>,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query(
                "INSERT INTO item_notes (project_id, id, item_id, author, at, text, published, \
                 source_key, tracker_author) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )
            .bind(int(project.get())?)
            .bind(int(note.id.get())?)
            .bind(int(note.item.get())?)
            .bind(int(note.by.get())?)
            .bind(nanos(note.at)?)
            .bind(note.text.as_str().to_owned())
            .bind(i64::from(note.publish))
            .bind(key.map(|key| key.as_str().to_owned()))
            .bind(
                note.tracker_author
                    .as_ref()
                    .map(|login| login.as_str().to_owned()),
            ),
        )
        .await?;
        Ok(())
    }

    async fn note_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<Note>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            note_columns!(),
            " FROM item_notes WHERE project_id = ?1 AND source_key = ?2"
        ))
        .bind(int(project.get())?)
        .bind(key.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(note)
            .transpose()
    }

    async fn private_notes_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<StoredNote>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            note_columns!(),
            ", source_key FROM item_notes WHERE project_id = ?1 AND item_id = ?2 AND author = ?3 ",
            "AND published = 0 AND tracker_author IS NULL ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(int(member.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                Ok(StoredNote {
                    note: note(row)?,
                    source_key: Fields::of(row, "item_notes")
                        .opt_parse("source_key", SourceKey::parse)?,
                })
            })
            .collect()
    }

    async fn bind_note_source_key(
        &mut self,
        project: ProjectId,
        note: NoteId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        let updated = self
            .run(
                sqlx::query(
                    "UPDATE item_notes SET source_key = ?3 \
                     WHERE project_id = ?1 AND id = ?2 AND source_key IS NULL",
                )
                .bind(int(project.get())?)
                .bind(int(note.get())?)
                .bind(key.as_str().to_owned()),
            )
            .await?;
        if updated != 1 {
            return Err(StoreError::Corrupt {
                what: "the unkeyed note could not be found".to_owned(),
            });
        }
        Ok(())
    }

    async fn notes_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<Note>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            note_columns!(),
            " FROM item_notes WHERE project_id = ?1 AND item_id = ?2 ORDER BY at DESC, id DESC"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.all(statement).await?.iter().map(note).collect()
    }

    async fn insert_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<bool> {
        let between = self.links_between(project, link.from, link.to).await?;
        if between
            .iter()
            .any(|known| known.kind == link.kind && known.answers(link.from, link.to))
        {
            return Ok(false);
        }
        self.run(
            sqlx::query(
                "INSERT INTO item_links (project_id, from_id, to_id, kind, by, at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .bind(int(project.get())?)
            .bind(int(link.from.get())?)
            .bind(int(link.to.get())?)
            .bind(link.kind.as_str())
            .bind(int(link.by.get())?)
            .bind(nanos(link.at)?),
        )
        .await?;
        Ok(true)
    }

    async fn delete_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM item_links \
             WHERE project_id = ?1 AND from_id = ?2 AND to_id = ?3 AND kind = ?4",
        )
        .bind(int(project.get())?)
        .bind(int(link.from.get())?)
        .bind(int(link.to.get())?)
        .bind(link.kind.as_str());
        self.run(statement).await?;
        Ok(())
    }

    async fn links_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<Link>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            link_columns!(),
            " FROM item_links WHERE project_id = ?1 AND from_id = ?2 UNION ALL SELECT ",
            link_columns!(),
            " FROM item_links WHERE project_id = ?1 AND to_id = ?2 ORDER BY at, from_id, to_id"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.all(statement).await?.iter().map(link).collect()
    }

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

    async fn items_in_queue(
        &mut self,
        project: ProjectId,
        filter: &QueueFilter,
        after: Option<&QueuePosition>,
        limit: usize,
    ) -> StoreResult<Vec<ItemState>> {
        let project = int(project.get())?;
        let stages = if filter.stages.is_empty() {
            None
        } else {
            let names: Vec<&str> = filter.stages.iter().map(|stage| stage.as_str()).collect();
            Some(json(&names)?)
        };
        let published = match &filter.published {
            Some(wanted) => Some((json(&wanted.prefixes)?, i64::from(wanted.published))),
            None => None,
        };
        let statement = sqlx::query(QUEUE)
            .bind(project)
            .bind(stages)
            .bind(filter.module.as_ref().map(|m| m.as_str().to_owned()))
            .bind(filter.severity.as_ref().map(ToString::to_string))
            .bind(filter.holder.map(|member| int(member.get())).transpose()?)
            .bind(filter.held.map(i64::from))
            .bind(after.map(|place| place.rank.as_str().to_owned()))
            .bind(after.map(|place| int(place.id.get())).transpose()?)
            .bind(i64::try_from(limit).unwrap_or(i64::MAX))
            .bind(published.as_ref().map(|(prefixes, _)| prefixes.clone()))
            .bind(published.map(|(_, wanted)| wanted))
            .bind(filter.parent.map(|parent| int(parent.get())).transpose()?);
        let rows = self.all(statement).await?;
        let mut states = Vec::with_capacity(rows.len());
        for row in &rows {
            let id = Fields::of(row, "items").int("id")?;
            let holds = self.holds_of(project, id).await?;
            let evidence = self.evidence_of(project, id).await?;
            states.push(state(row, holds, evidence)?);
        }
        Ok(states)
    }

    async fn all_holds(&mut self, project: ProjectId) -> StoreResult<Vec<(ItemId, Hold)>> {
        let statement = sqlx::query(
            "SELECT id, item_id, kind, text, set_by, set_at FROM item_holds \
             WHERE project_id = ?1 ORDER BY item_id, set_at, id",
        )
        .bind(int(project.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let item = ItemId(Fields::of(row, "item_holds").number("item_id")?);
                Ok((item, hold(row)?))
            })
            .collect()
    }

    async fn item_by_import_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<ItemId>> {
        let statement =
            sqlx::query("SELECT id FROM items WHERE project_id = ?1 AND import_key = ?2")
                .bind(int(project.get())?)
                .bind(key.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Ok(ItemId(Fields::of(row, "items").number("id")?)))
            .transpose()
    }

    async fn set_item_import_key(
        &mut self,
        project: ProjectId,
        id: ItemId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query("UPDATE items SET import_key = ?3 WHERE project_id = ?1 AND id = ?2")
                .bind(int(project.get())?)
                .bind(int(id.get())?)
                .bind(key.as_str().to_owned()),
        )
        .await?;
        Ok(())
    }

    async fn set_item_ref(
        &mut self,
        project: ProjectId,
        id: ItemId,
        reference: &ExternalRef,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query("UPDATE items SET external_ref = ?3 WHERE project_id = ?1 AND id = ?2")
                .bind(int(project.get())?)
                .bind(int(id.get())?)
                .bind(reference.to_string()),
        )
        .await?;
        Ok(())
    }

    async fn insert_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query(
                "INSERT INTO item_evidence (project_id, item_id, author, at, text, hash) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .bind(int(project.get())?)
            .bind(int(evidence.item.get())?)
            .bind(int(evidence.by.get())?)
            .bind(nanos(evidence.at)?)
            .bind(evidence.text.as_str().to_owned())
            .bind(evidence.digest.as_str().to_owned()),
        )
        .await?;
        Ok(())
    }

    async fn attest_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()> {
        let changed = self
            .run(
                sqlx::query(
                    "UPDATE item_evidence SET author = ?4, at = ?5 \
                 WHERE project_id = ?1 AND item_id = ?2 AND hash = ?3",
                )
                .bind(int(project.get())?)
                .bind(int(evidence.item.get())?)
                .bind(evidence.digest.as_str().to_owned())
                .bind(int(evidence.by.get())?)
                .bind(nanos(evidence.at)?),
            )
            .await?;
        if changed != 1 {
            return Err(StoreError::Corrupt {
                what: "the evidence being attested is missing".to_owned(),
            });
        }
        Ok(())
    }

    async fn evidence_given(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenEvidence>> {
        let statement = sqlx::query(
            "SELECT item_id, author, at, text, hash FROM item_evidence \
             WHERE project_id = ?1 AND item_id = ?2 ORDER BY at, rowid",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.all(statement).await?.iter().map(given).collect()
    }
}

#[async_trait]
impl ItemFacts for SqliteTx {
    async fn computed_links(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<ComputedLinks> {
        let statement = sqlx::query(
            "SELECT e.id, e.project_id, e.kind, e.payload, e.at \
             FROM event_items x JOIN events e ON e.id = x.event_id \
             WHERE x.project_id = ?1 AND x.item_id = ?2 \
             AND e.kind IN (SELECT value FROM json_each(?3)) ORDER BY x.event_id",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(json(&PULL_REQUEST_EVENTS)?);
        let kinds = self
            .all(statement)
            .await?
            .iter()
            .map(|row| event(row).map(|event| event.kind))
            .collect::<StoreResult<Vec<_>>>()?;
        Ok(ComputedLinks {
            pull_requests: pull_requests(&kinds),
            footprints: self.footprints_of(project, item).await?,
        })
    }
}

impl SqliteTx {
    /// The links between two items, either way round.
    async fn links_between(
        &mut self,
        project: ProjectId,
        a: ItemId,
        b: ItemId,
    ) -> StoreResult<Vec<Link>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            link_columns!(),
            " FROM item_links WHERE project_id = ?1 \
             AND ((from_id = ?2 AND to_id = ?3) OR (from_id = ?3 AND to_id = ?2))"
        ))
        .bind(int(project.get())?)
        .bind(int(a.get())?)
        .bind(int(b.get())?);
        self.all(statement).await?.iter().map(link).collect()
    }
}

/// The item ids a query read, in its order.
fn ids(rows: Vec<SqliteRow>) -> StoreResult<Vec<ItemId>> {
    rows.iter()
        .map(|row| Ok(ItemId(Fields::of(row, "item_holds").number("item_id")?)))
        .collect()
}
