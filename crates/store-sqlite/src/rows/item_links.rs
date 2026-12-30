//! The links between work items.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{ItemLinkRows, StoreResult};
use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::item::{Link, LinkKind};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos};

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

/// The columns a link is read from.
macro_rules! link_columns {
    () => {
        "from_id, to_id, kind, by, at"
    };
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

#[async_trait]
impl ItemLinkRows for SqliteTx {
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
}
