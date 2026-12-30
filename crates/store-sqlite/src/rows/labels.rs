//! The labels of a project.

use async_trait::async_trait;

use yw_app::ports::{LabelRows, StoreResult};
use yw_app::records::KeptLabel;
use yw_domain::colour::Colour;
use yw_domain::ids::ProjectId;
use yw_domain::label::{Label, LabelName};

use crate::SqliteTx;
use crate::codec::{Fields, int};

#[async_trait]
impl LabelRows for SqliteTx {
    async fn labels(&mut self, project: ProjectId) -> StoreResult<Vec<KeptLabel>> {
        let statement = sqlx::query(
            "SELECT name, colour, (SELECT count(*) FROM item_labels l \
             WHERE l.project_id = labels.project_id AND l.label = labels.name) AS items \
             FROM labels WHERE project_id = ?1 ORDER BY name",
        )
        .bind(int(project.get())?);
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                let f = Fields::of(row, "labels");
                Ok(KeptLabel {
                    label: Label {
                        name: f.parse("name", LabelName::parse)?,
                        colour: f.parse("colour", Colour::parse)?,
                    },
                    items: f.number("items")?,
                })
            })
            .collect()
    }

    // An `INSERT OR REPLACE` would delete the row first, and with it the label of every item.
    async fn put_label(&mut self, project: ProjectId, label: &Label) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO labels (project_id, name, colour) VALUES (?1, ?2, ?3) \
             ON CONFLICT (project_id, name) DO UPDATE SET colour = excluded.colour",
        )
        .bind(int(project.get())?)
        .bind(label.name.as_str())
        .bind(label.colour.as_str());
        self.run(statement).await?;
        Ok(())
    }

    async fn rename_label(
        &mut self,
        project: ProjectId,
        before: &LabelName,
        after: &LabelName,
    ) -> StoreResult<()> {
        let statement =
            sqlx::query("UPDATE labels SET name = ?3 WHERE project_id = ?1 AND name = ?2")
                .bind(int(project.get())?)
                .bind(before.as_str())
                .bind(after.as_str());
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_label(&mut self, project: ProjectId, name: &LabelName) -> StoreResult<()> {
        let statement = sqlx::query("DELETE FROM labels WHERE project_id = ?1 AND name = ?2")
            .bind(int(project.get())?)
            .bind(name.as_str());
        self.run(statement).await?;
        Ok(())
    }
}
