//! Projects.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{ProjectRows, StoreResult};
use yw_app::public_url::PublicUrl;
use yw_app::records::{Moved, ProjectRecord};
use yw_domain::ids::ProjectId;
use yw_domain::project::ProjectSlug;

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos, opt_nanos};

/// The columns of a project, as [`project`] reads them.
macro_rules! project_cols {
    () => {
        "id, slug, created_at, moved_at, moved_to"
    };
}

fn id(row: &SqliteRow) -> StoreResult<ProjectId> {
    Ok(ProjectId(Fields::of(row, "projects").number("id")?))
}

fn project(row: &SqliteRow) -> StoreResult<ProjectRecord> {
    let f = Fields::of(row, "projects");
    let moved = f
        .opt_time("moved_at")?
        .map(|at| {
            f.opt_parse("moved_to", PublicUrl::parse)
                .map(|to| Moved { at, to })
        })
        .transpose()?;
    Ok(ProjectRecord {
        id: ProjectId(f.number("id")?),
        slug: f.parse("slug", ProjectSlug::parse)?,
        created_at: f.time("created_at")?,
        moved,
    })
}

/// What `moved_at` and `moved_to` hold for this mark.
fn moved_columns(moved: Option<&Moved>) -> StoreResult<(Option<i64>, Option<String>)> {
    let at = opt_nanos(moved.map(|moved| moved.at))?;
    let to = moved
        .and_then(|moved| moved.to.as_ref())
        .map(|to| to.as_str().to_owned());
    Ok((at, to))
}

#[async_trait]
impl ProjectRows for SqliteTx {
    async fn insert_project(&mut self, record: &ProjectRecord) -> StoreResult<()> {
        let (moved_at, moved_to) = moved_columns(record.moved.as_ref())?;
        let statement = sqlx::query(concat!(
            "INSERT INTO projects (",
            project_cols!(),
            ") VALUES (?1, ?2, ?3, ?4, ?5)"
        ))
        .bind(int(record.id.get())?)
        .bind(record.slug.as_str().to_owned())
        .bind(nanos(record.created_at)?)
        .bind(moved_at)
        .bind(moved_to);
        self.run(statement).await?;
        Ok(())
    }

    async fn project(&mut self, id: ProjectId) -> StoreResult<Option<ProjectRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            project_cols!(),
            " FROM projects WHERE id = ?1"
        ))
        .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(project)
            .transpose()
    }

    async fn project_by_slug(&mut self, slug: &ProjectSlug) -> StoreResult<Option<ProjectRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            project_cols!(),
            " FROM projects WHERE slug = ?1"
        ))
        .bind(slug.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(project)
            .transpose()
    }

    async fn project_ids(&mut self) -> StoreResult<Vec<ProjectId>> {
        let statement = sqlx::query("SELECT id FROM projects ORDER BY id");
        self.all(statement).await?.iter().map(id).collect()
    }

    async fn live_project_ids(&mut self) -> StoreResult<Vec<ProjectId>> {
        let statement = sqlx::query("SELECT id FROM projects WHERE moved_at IS NULL ORDER BY id");
        self.all(statement).await?.iter().map(id).collect()
    }

    async fn set_project_moved(
        &mut self,
        project: ProjectId,
        moved: Option<&Moved>,
    ) -> StoreResult<()> {
        let (moved_at, moved_to) = moved_columns(moved)?;
        let statement =
            sqlx::query("UPDATE projects SET moved_at = ?2, moved_to = ?3 WHERE id = ?1")
                .bind(int(project.get())?)
                .bind(moved_at)
                .bind(moved_to);
        self.run(statement).await?;
        Ok(())
    }
}
