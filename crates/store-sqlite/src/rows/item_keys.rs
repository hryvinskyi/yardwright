//! The import key and the outside reference of a work item.

use async_trait::async_trait;

use yw_app::ports::{ItemKeyRows, StoreResult};
use yw_app::records::SourceKey;
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::ExternalRef;

use crate::SqliteTx;
use crate::codec::{Fields, int};

#[async_trait]
impl ItemKeyRows for SqliteTx {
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
}
