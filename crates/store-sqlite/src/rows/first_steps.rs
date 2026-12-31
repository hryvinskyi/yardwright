//! The steps members took to their first run.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_app::ports::{FirstStepRows, StoreResult};
use yw_domain::first_steps::FirstStep;
use yw_domain::ids::{MemberId, ProjectId};

use crate::SqliteTx;
use crate::codec::{Fields, int};

const STEPS: &str = "first_steps";

#[async_trait]
impl FirstStepRows for SqliteTx {
    async fn first_steps(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<BTreeSet<FirstStep>> {
        let statement =
            sqlx::query("SELECT step FROM first_steps WHERE project_id = ?1 AND member_id = ?2")
                .bind(int(project.get())?)
                .bind(int(member.get())?);
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| Fields::of(row, STEPS).parse("step", FirstStep::parse))
            .collect()
    }

    async fn save_first_steps(
        &mut self,
        project: ProjectId,
        member: MemberId,
        steps: &BTreeSet<FirstStep>,
    ) -> StoreResult<()> {
        for step in steps {
            let statement = sqlx::query(
                "INSERT INTO first_steps (project_id, member_id, step) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (project_id, member_id, step) DO NOTHING",
            )
            .bind(int(project.get())?)
            .bind(int(member.get())?)
            .bind(step.name());
            self.run(statement).await?;
        }
        Ok(())
    }

    async fn delete_first_steps_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        let statement =
            sqlx::query("DELETE FROM first_steps WHERE project_id = ?1 AND member_id = ?2")
                .bind(int(project.get())?)
                .bind(int(member.get())?);
        self.run(statement).await?;
        Ok(())
    }
}
