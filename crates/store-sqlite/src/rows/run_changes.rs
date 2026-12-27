//! What managed runs changed.

use async_trait::async_trait;

use yw_app::ports::{RunChangeRows, StoreResult};
use yw_domain::ids::ProjectId;
use yw_domain::run::RunKey;
use yw_domain::run::changes::{ChangesTally, RunChanges};

use crate::SqliteTx;
use crate::codec::{Fields, int, json};

const CHANGES: &str = "run_changes";

#[async_trait]
impl RunChangeRows for SqliteTx {
    async fn run_changes(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<RunChanges>> {
        let statement =
            sqlx::query("SELECT body FROM run_changes WHERE project_id = ?1 AND run = ?2")
                .bind(int(project.get())?)
                .bind(run.as_str());
        let row = self.optional(statement).await?;
        row.map(|row| Fields::of(&row, CHANGES).json("body"))
            .transpose()
    }

    async fn save_run_changes(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        changes: &RunChanges,
    ) -> StoreResult<()> {
        let ChangesTally {
            files,
            added,
            removed,
        } = changes.tally();
        let statement = sqlx::query(
            "INSERT INTO run_changes (project_id, run, told, files, added, removed, body) \
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6) \
             ON CONFLICT (project_id, run) DO UPDATE SET told = run_changes.told + 1, \
             files = excluded.files, added = excluded.added, removed = excluded.removed, \
             body = excluded.body",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(i64::from(files))
        .bind(i64::from(added))
        .bind(i64::from(removed))
        .bind(json(changes)?);
        self.run(statement).await?;
        Ok(())
    }
}
