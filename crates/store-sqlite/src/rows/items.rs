//! Work items.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{ItemRows, StoreResult};
use yw_app::records::{ItemFilter, ItemRecord};
use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::item::{
    EvidenceDigest, ExternalRef, Hold, ItemRepository, ItemState, ItemStatus, Listed, Priority,
    Rank, Severity, SourceId, SourceStatus, Stage, Summary, Title,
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
    ", severity, module, environment, work_type, summary, rank, stage, parent \
     FROM items WHERE project_id = ?1 AND id = ?2"
);

/// The statement that reads a project's items (`?1`) as their aggregate holds them, in queue
/// order: by rank, then id. Each filter matches every item when its argument is null: the stages
/// a JSON array of stage names (`?2`), the module (`?3`), the severity (`?4`), the member holding a
/// claim on it (`?5`), whether it holds a hold (`?6`, 0 or 1), and the place in the queue it comes
/// after, a rank (`?7`) and an id (`?8`). At most `?9` items.
pub(super) const QUEUE: &str = concat!(
    "SELECT ",
    columns!(),
    ", severity, module, environment, work_type, summary, rank, stage, parent FROM items \
     WHERE project_id = ?1 \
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
     ORDER BY rank, id LIMIT ?9"
);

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
        rank: f.parse("rank", Rank::parse)?,
        holds,
        stage: f.parse("stage", Stage::parse)?,
        evidence,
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
