//! The items that are part of another.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{StoreResult, SubtaskRows};
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::Subtask;

use crate::SqliteTx;
use crate::codec::{Fields, int};

/// The items of a project (`?1`) that are part of another, in queue order.
const SUBTASKS: &str = "SELECT id, parent, status, closed FROM items \
     WHERE project_id = ?1 AND parent IS NOT NULL ORDER BY rank, id";

fn subtask(row: &SqliteRow) -> StoreResult<Subtask> {
    let f = Fields::of(row, "items");
    Ok(Subtask {
        item: ItemId(f.number("id")?),
        parent: ItemId(f.number("parent")?),
        status: f.named("status")?,
        closed: f.flag("closed")?,
    })
}

#[async_trait]
impl SubtaskRows for SqliteTx {
    async fn subtasks(&mut self, project: ProjectId) -> StoreResult<Vec<Subtask>> {
        let statement = sqlx::query(SUBTASKS).bind(int(project.get())?);
        self.all(statement).await?.iter().map(subtask).collect()
    }
}
