//! Projects.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{ProjectRows, StoreResult};
use yw_app::public_url::PublicUrl;
use yw_app::records::{Moved, ProjectRecord};
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::project::{Ends, ProjectLook, ProjectName, ProjectSlug};

use crate::SqliteTx;
use crate::codec::{Fields, int, name, nanos, opt_nanos};

/// The columns of a project, as [`project`] reads them.
macro_rules! project_cols {
    () => {
        "id, slug, name, colour, created_at, moved_at, moved_to, ends_at, ends_by, erasing_since"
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
    let by = f.opt_number("ends_by")?.map(MemberId);
    let erasing_since = f.opt_time("erasing_since")?;
    let ends = f.opt_time("ends_at")?.map(|at| Ends {
        at,
        by,
        erasing_since,
    });
    Ok(ProjectRecord {
        id: ProjectId(f.number("id")?),
        slug: f.parse("slug", ProjectSlug::parse)?,
        look: ProjectLook {
            name: f.opt_parse("name", ProjectName::parse)?,
            colour: f.named("colour")?,
        },
        created_at: f.time("created_at")?,
        moved,
        ends,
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

/// What `name` and `colour` hold for this look.
fn look_columns(look: &ProjectLook) -> StoreResult<(Option<String>, String)> {
    let called = look.name.as_ref().map(|name| name.as_str().to_owned());
    Ok((called, name(&look.colour)?))
}

/// What `ends_at`, `ends_by` and `erasing_since` hold for this mark.
type EndsColumns = (Option<i64>, Option<i64>, Option<i64>);

fn ends_columns(ends: Option<&Ends>) -> StoreResult<EndsColumns> {
    let by = ends.and_then(|ends| ends.by);
    Ok((
        opt_nanos(ends.map(|ends| ends.at))?,
        by.map(|by| int(by.get())).transpose()?,
        opt_nanos(ends.and_then(|ends| ends.erasing_since))?,
    ))
}

#[async_trait]
impl ProjectRows for SqliteTx {
    async fn insert_project(&mut self, record: &ProjectRecord) -> StoreResult<()> {
        let (called, colour) = look_columns(&record.look)?;
        let (moved_at, moved_to) = moved_columns(record.moved.as_ref())?;
        let (ends_at, ends_by, erasing_since) = ends_columns(record.ends.as_ref())?;
        let statement = sqlx::query(concat!(
            "INSERT INTO projects (",
            project_cols!(),
            ") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
        ))
        .bind(int(record.id.get())?)
        .bind(record.slug.as_str().to_owned())
        .bind(called)
        .bind(colour)
        .bind(nanos(record.created_at)?)
        .bind(moved_at)
        .bind(moved_to)
        .bind(ends_at)
        .bind(ends_by)
        .bind(erasing_since);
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
        let statement = sqlx::query(concat!(
            "SELECT id FROM projects WHERE id NOT IN ",
            closed_projects!(),
            " ORDER BY id"
        ));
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

    async fn set_project_look(
        &mut self,
        project: ProjectId,
        look: &ProjectLook,
    ) -> StoreResult<()> {
        let (called, colour) = look_columns(look)?;
        let statement = sqlx::query("UPDATE projects SET name = ?2, colour = ?3 WHERE id = ?1")
            .bind(int(project.get())?)
            .bind(called)
            .bind(colour);
        self.run(statement).await?;
        Ok(())
    }

    async fn set_project_ends(
        &mut self,
        project: ProjectId,
        ends: Option<&Ends>,
    ) -> StoreResult<()> {
        let (ends_at, ends_by, erasing_since) = ends_columns(ends)?;
        let statement = sqlx::query(
            "UPDATE projects SET ends_at = ?2, ends_by = ?3, erasing_since = ?4 WHERE id = ?1",
        )
        .bind(int(project.get())?)
        .bind(ends_at)
        .bind(ends_by)
        .bind(erasing_since);
        self.run(statement).await?;
        Ok(())
    }

    async fn ended_project_ids(&mut self, now: OffsetDateTime) -> StoreResult<Vec<ProjectId>> {
        let statement =
            sqlx::query("SELECT id FROM projects WHERE ends_at <= ?1 ORDER BY ends_at, id")
                .bind(nanos(now)?);
        self.all(statement).await?.iter().map(id).collect()
    }
}
