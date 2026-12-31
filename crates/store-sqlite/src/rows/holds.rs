//! The holds set on work items.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{HoldRows, StoreResult};
use yw_app::records::SourceKey;
use yw_domain::ids::{HoldId, ItemId, MemberId, ProjectId};
use yw_domain::item::{Hold, HoldText};

use crate::SqliteTx;
use crate::codec::{Fields, int};

pub(super) fn hold(row: &SqliteRow) -> StoreResult<Hold> {
    let f = Fields::of(row, "item_holds");
    Ok(Hold {
        id: HoldId(f.number("id")?),
        kind: f.json("kind")?,
        text: f.parse("text", HoldText::parse)?,
        set_by: MemberId(f.number("set_by")?),
        set_at: f.time("set_at")?,
    })
}

impl SqliteTx {
    /// The holds of an item, in the order they were set.
    pub(super) async fn holds_of(&mut self, project: i64, item: i64) -> StoreResult<Vec<Hold>> {
        let statement = sqlx::query(
            "SELECT id, kind, text, set_by, set_at FROM item_holds \
             WHERE project_id = ?1 AND item_id = ?2 ORDER BY set_at, id",
        )
        .bind(project)
        .bind(item);
        self.all(statement).await?.iter().map(hold).collect()
    }
}

/// The item ids a query read, in its order.
fn ids(rows: Vec<SqliteRow>) -> StoreResult<Vec<ItemId>> {
    rows.iter()
        .map(|row| Ok(ItemId(Fields::of(row, "item_holds").number("item_id")?)))
        .collect()
}

#[async_trait]
impl HoldRows for SqliteTx {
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
}
