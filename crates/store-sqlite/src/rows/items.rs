//! Work items.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{ItemRows, StoreResult};
use yw_app::records::{ItemFilter, ItemRecord};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{HoldId, ItemId, MemberId, ProjectId};
use yw_domain::item::{
    EvidenceDigest, ExternalRef, Hold, HoldText, ItemRepository, ItemState, ItemStatus, Listed,
    Priority, QaOutcome, QaReport, QaResult, QaSummary, Rank, Severity, SourceId, SourceStatus,
    Stage, Summary, Title,
};
use yw_domain::member::ExternalLogin;
use yw_domain::repo::{RemoteUrl, RepoId};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, name, nanos};
use crate::error::corrupt;

/// The columns an item is read from.
macro_rules! columns {
    () => {
        "id, external_ref, title, status, repo, remote, areas_hint, priority, source_status, \
         closed, source, created_by, tracker_author, created_at"
    };
}

/// The columns an outcome of a check is read from. Each has a name no column of `items` has, so that
/// they are read beside an item's.
macro_rules! qa_columns {
    () => {
        "qa_result, qa_commit, qa_summary, qa_needs_person, qa_hold, qa_told_by, qa_told_at, \
         qa_went_back"
    };
}
pub(super) use qa_columns;

/// The labels of an item, as one JSON array of their names.
macro_rules! labels_column {
    () => {
        ", (SELECT json_group_array(l.label) FROM item_labels l \
         WHERE l.project_id = items.project_id AND l.item_id = items.id) AS labels"
    };
}

/// The items, each beside what the last check of its work came to, when it had one.
macro_rules! items_checked {
    () => {
        " FROM items LEFT JOIN item_qa \
         ON item_qa.project_id = items.project_id AND item_qa.item_id = items.id"
    };
}

/// The repository as its two columns: a listed repository's id, or an unlisted one's remote.
fn repository_columns(repository: &ItemRepository) -> (Option<String>, Option<String>) {
    match repository {
        ItemRepository::Listed(repo) => (Some(repo.as_str().to_owned()), None),
        ItemRepository::Unlisted(remote) => (None, Some(remote.as_str().to_owned())),
        ItemRepository::Unnamed => (None, None),
    }
}

fn repository(f: &Fields<'_>) -> StoreResult<ItemRepository> {
    let repo = f.opt_parse("repo", RepoId::parse)?;
    let remote = f.opt_parse("remote", RemoteUrl::parse)?;
    match (repo, remote) {
        (Some(repo), None) => Ok(ItemRepository::Listed(repo)),
        (None, Some(remote)) => Ok(ItemRepository::Unlisted(remote)),
        (None, None) => Ok(ItemRepository::Unnamed),
        (Some(_), Some(_)) => Err(f.bad("remote", "set beside repo")),
    }
}

fn item(row: &SqliteRow) -> StoreResult<ItemRecord> {
    let f = Fields::of(row, "items");
    Ok(ItemRecord {
        id: ItemId(f.number("id")?),
        external_ref: f.opt_parse("external_ref", ExternalRef::parse)?,
        title: f.parse("title", Title::parse)?,
        status: f.named("status")?,
        repository: repository(&f)?,
        areas_hint: f.json("areas_hint")?,
        priority: {
            let number = u8::try_from(f.int("priority")?)
                .map_err(|_| f.bad("priority", "not a priority"))?;
            Priority::new(number).map_err(|error| f.bad("priority", error))?
        },
        source_status: f.opt_parse("source_status", SourceStatus::parse)?,
        closed: f.flag("closed")?,
        source: f.opt_parse("source", SourceId::parse)?,
        created_by: MemberId(f.number("created_by")?),
        tracker_author: f.opt_parse("tracker_author", ExternalLogin::parse)?,
        created_at: f.time("created_at")?,
    })
}

/// The statement that reads an item as its aggregate holds it, by project (`?1`) and id (`?2`).
pub(super) const STATE: &str = concat!(
    "SELECT ",
    columns!(),
    ", severity, module, environment, work_type, summary, rank, stage, parent, ",
    qa_columns!(),
    labels_column!(),
    items_checked!(),
    " WHERE items.project_id = ?1 AND id = ?2"
);

/// The statement that reads a project's items (`?1`) as their aggregate holds them, in queue
/// order: by rank, then id. Each filter matches every item when its argument is null: the stages
/// a JSON array of stage names (`?2`), the module (`?3`), the severity (`?4`), the member holding a
/// claim on it (`?5`), whether it holds a hold (`?6`, 0 or 1), and the place in the queue it comes
/// after, a rank (`?7`) and an id (`?8`). At most `?9` items. The labels an item has one of are a JSON
/// array of names (`?13`); beside them, `?14` says whether an item with no label matches (0 or 1).
pub(super) const QUEUE: &str = concat!(
    "SELECT ",
    columns!(),
    ", severity, module, environment, work_type, summary, rank, stage, parent, ",
    qa_columns!(),
    labels_column!(),
    items_checked!(),
    " WHERE items.project_id = ?1 \
     AND (?2 IS NULL OR stage IN (SELECT value FROM json_each(?2))) \
     AND (?3 IS NULL OR module = ?3) \
     AND (?4 IS NULL OR severity = ?4) \
     AND (?5 IS NULL OR EXISTS (SELECT 1 FROM claims c WHERE c.project_id = items.project_id \
          AND c.item_id = items.id AND c.member_id = ?5)) \
     AND (?6 IS NULL OR EXISTS (SELECT 1 FROM item_holds h WHERE h.project_id = items.project_id \
          AND h.item_id = items.id) = ?6) \
     AND (?7 IS NULL OR rank > ?7 OR (rank = ?7 AND id > ?8)) \
     AND (?10 IS NULL OR EXISTS (SELECT 1 FROM json_each(?10) p \
          WHERE substr(items.external_ref, 1, length(p.value)) = p.value) = ?11) \
     AND (?12 IS NULL OR parent = ?12) \
     AND (?13 IS NULL OR EXISTS (SELECT 1 FROM item_labels l WHERE l.project_id = items.project_id \
          AND l.item_id = items.id AND l.label IN (SELECT value FROM json_each(?13))) \
          OR (?14 = 1 AND NOT EXISTS (SELECT 1 FROM item_labels l \
              WHERE l.project_id = items.project_id AND l.item_id = items.id))) \
     ORDER BY rank, id LIMIT ?9"
);

/// What the last check came to, read from [`qa_columns`]; `None` beside an item that had none.
pub(super) fn qa_outcome(row: &SqliteRow) -> StoreResult<Option<QaOutcome>> {
    let f = Fields::of(row, "item_qa");
    let Some(result) = f.opt_parse("qa_result", QaResult::parse)? else {
        return Ok(None);
    };
    Ok(Some(QaOutcome {
        report: QaReport {
            result,
            commit: f.opt_parse("qa_commit", CommitSha::parse)?,
            summary: f.parse("qa_summary", QaSummary::parse)?,
            needs_person: f.opt_parse("qa_needs_person", HoldText::parse)?,
        },
        hold: f.opt_number("qa_hold")?.map(HoldId),
        by: MemberId(f.number("qa_told_by")?),
        at: f.time("qa_told_at")?,
        went_back: f.flag("qa_went_back")?,
    }))
}

/// An item read with [`STATE`], with the holds and evidence digests read beside it.
pub(super) fn state(
    row: &SqliteRow,
    holds: Vec<Hold>,
    evidence: BTreeSet<EvidenceDigest>,
) -> StoreResult<ItemState> {
    let record = item(row)?;
    let f = Fields::of(row, "items");
    Ok(ItemState {
        id: record.id,
        external_ref: record.external_ref,
        title: record.title,
        status: record.status,
        repository: record.repository,
        areas_hint: record.areas_hint,
        priority: record.priority,
        source_status: record.source_status,
        closed: record.closed,
        source: record.source,
        created_by: record.created_by,
        tracker_author: record.tracker_author,
        created_at: record.created_at,
        severity: f.opt_parse("severity", Severity::parse)?,
        module: f.opt_parse("module", Listed::restore)?,
        environment: f.opt_parse("environment", Listed::restore)?,
        work_type: f.opt_parse("work_type", Listed::restore)?,
        summary: f.parse("summary", Summary::parse)?,
        parent: f.opt_number("parent")?.map(ItemId),
        labels: f.json("labels")?,
        rank: f.parse("rank", Rank::parse)?,
        holds,
        stage: f.parse("stage", Stage::parse)?,
        evidence,
        qa: qa_outcome(row)?,
    })
}

/// The first stage, in the order work goes through them, an item in this claim state may be at.
fn first_stage(status: ItemStatus) -> Stage {
    Stage::ALL
        .into_iter()
        .find(|stage| stage.admits(status))
        .unwrap_or(Stage::Open)
}

#[async_trait]
impl ItemRows for SqliteTx {
    async fn insert_item(&mut self, project: ProjectId, record: &ItemRecord) -> StoreResult<()> {
        let (repo, remote) = repository_columns(&record.repository);
        let last = self
            .one(
                sqlx::query("SELECT MAX(rank) AS rank FROM items WHERE project_id = ?1")
                    .bind(int(project.get())?),
            )
            .await?;
        let last = Fields::of(&last, "items").opt_parse("rank", Rank::parse)?;
        let rank =
            Rank::between(last.as_ref(), None).map_err(|error| corrupt(error.to_string()))?;
        let statement = sqlx::query(
            "INSERT INTO items (project_id, id, external_ref, title, status, repo, remote, \
             created_by, created_at, areas_hint, priority, source_status, closed, source, rank, \
             stage, tracker_author) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        )
        .bind(int(project.get())?)
        .bind(int(record.id.get())?)
        .bind(record.external_ref.as_ref().map(ToString::to_string))
        .bind(record.title.as_str().to_owned())
        .bind(name(&record.status)?)
        .bind(repo)
        .bind(remote)
        .bind(int(record.created_by.get())?)
        .bind(nanos(record.created_at)?)
        .bind(json(&record.areas_hint)?)
        .bind(i64::from(record.priority.get()))
        .bind(record.source_status.as_ref().map(|s| s.as_str().to_owned()))
        .bind(i64::from(record.closed))
        .bind(record.source.as_ref().map(|s| s.as_str().to_owned()))
        .bind(rank.as_str().to_owned())
        .bind(first_stage(record.status).as_str())
        .bind(
            record
                .tracker_author
                .as_ref()
                .map(|login| login.as_str().to_owned()),
        );
        self.run(statement).await?;
        Ok(())
    }

    async fn item(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<ItemRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM items WHERE project_id = ?1 AND id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(item)
            .transpose()
    }

    async fn item_by_ref(
        &mut self,
        project: ProjectId,
        reference: &ExternalRef,
    ) -> StoreResult<Option<ItemRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM items WHERE project_id = ?1 AND external_ref = ?2"
        ))
        .bind(int(project.get())?)
        .bind(reference.to_string());
        self.optional(statement)
            .await?
            .as_ref()
            .map(item)
            .transpose()
    }

    async fn items_of(
        &mut self,
        project: ProjectId,
        ids: &BTreeSet<ItemId>,
    ) -> StoreResult<Vec<ItemRecord>> {
        let wanted = ids
            .iter()
            .map(|id| int(id.get()))
            .collect::<StoreResult<Vec<i64>>>()?;
        let statement = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM items i WHERE i.project_id = ?1 \
             AND i.id IN (SELECT value FROM json_each(?2)) ORDER BY i.id"
        ))
        .bind(int(project.get())?)
        .bind(json(&wanted)?);
        self.all(statement).await?.iter().map(item).collect()
    }

    async fn items(
        &mut self,
        project: ProjectId,
        filter: &ItemFilter,
    ) -> StoreResult<Vec<ItemRecord>> {
        let status = filter.status.as_ref().map(name).transpose()?;
        let holder = filter.holder.map(|member| int(member.get())).transpose()?;
        let statement = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM items i WHERE i.project_id = ?1 \
             AND (?2 IS NULL OR i.status = ?2) \
             AND (?3 IS NULL OR EXISTS (SELECT 1 FROM claims c WHERE c.project_id = i.project_id \
                  AND c.item_id = i.id AND c.member_id = ?3)) \
             AND (?4 IS NULL OR i.external_ref = ?4) \
             ORDER BY i.id"
        ))
        .bind(int(project.get())?)
        .bind(status)
        .bind(holder)
        .bind(filter.external_ref.as_ref().map(ToString::to_string));
        self.all(statement).await?.iter().map(item).collect()
    }

    async fn item_ids_after(
        &mut self,
        project: ProjectId,
        after: Option<ItemId>,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>> {
        let statement = sqlx::query(
            "SELECT id FROM items WHERE project_id = ?1 AND id > coalesce(?2, -1) \
             ORDER BY id LIMIT ?3",
        )
        .bind(int(project.get())?)
        .bind(after.map(|id| int(id.get())).transpose()?)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX));
        let rows = self.all(statement).await?;
        let ids = rows.iter().map(|row| Fields::of(row, "items").number("id"));
        ids.map(|id| id.map(ItemId)).collect()
    }

    async fn count_items(&mut self, project: ProjectId) -> StoreResult<u64> {
        let statement = sqlx::query("SELECT COUNT(*) AS items FROM items WHERE project_id = ?1")
            .bind(int(project.get())?);
        Fields::of(&self.one(statement).await?, "items").number("items")
    }

    async fn set_item_status(
        &mut self,
        project: ProjectId,
        id: ItemId,
        status: ItemStatus,
    ) -> StoreResult<()> {
        let statement =
            sqlx::query("UPDATE items SET status = ?3 WHERE project_id = ?1 AND id = ?2")
                .bind(int(project.get())?)
                .bind(int(id.get())?)
                .bind(name(&status)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn update_item(&mut self, project: ProjectId, record: &ItemRecord) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE items SET title = ?3, areas_hint = ?4, priority = ?5, source_status = ?6, \
             closed = ?7, source = ?8 WHERE project_id = ?1 AND id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(record.id.get())?)
        .bind(record.title.as_str().to_owned())
        .bind(json(&record.areas_hint)?)
        .bind(i64::from(record.priority.get()))
        .bind(record.source_status.as_ref().map(|s| s.as_str().to_owned()))
        .bind(i64::from(record.closed))
        .bind(record.source.as_ref().map(|s| s.as_str().to_owned()));
        self.run(statement).await?;
        Ok(())
    }
}
