//! A work item as its aggregate holds it: its fields, rank and stage, its holds and evidence, and what
//! the last check of its work came to.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_app::ports::{ItemStateRows, StoreResult};
use yw_app::records::KeptQa;
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::{EvidenceDigest, ItemState, QaOutcome, Stage};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, name, nanos};
use crate::rows::holds::hold;
use crate::rows::item_facts::item_ids;
use crate::rows::items::{STATE, qa_columns, qa_outcome, state};

impl SqliteTx {
    /// Keeps what the last check of an item's work came to, in place of what the one before it did.
    async fn save_qa(&mut self, project: i64, item: i64, outcome: &QaOutcome) -> StoreResult<()> {
        let report = &outcome.report;
        self.run(
            sqlx::query(
                "INSERT INTO item_qa (project_id, item_id, qa_result, qa_commit, qa_summary, \
                 qa_needs_person, qa_hold, qa_told_by, qa_told_at, qa_went_back) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
                 ON CONFLICT (project_id, item_id) DO UPDATE SET \
                 qa_result = excluded.qa_result, qa_commit = excluded.qa_commit, \
                 qa_summary = excluded.qa_summary, qa_needs_person = excluded.qa_needs_person, \
                 qa_hold = excluded.qa_hold, qa_told_by = excluded.qa_told_by, \
                 qa_told_at = excluded.qa_told_at, qa_went_back = excluded.qa_went_back",
            )
            .bind(project)
            .bind(item)
            .bind(report.result.as_str())
            .bind(report.commit.as_ref().map(|sha| sha.as_str().to_owned()))
            .bind(report.summary.as_str().to_owned())
            .bind(
                report
                    .needs_person
                    .as_ref()
                    .map(|why| why.as_str().to_owned()),
            )
            .bind(outcome.hold.map(|hold| int(hold.get())).transpose()?)
            .bind(int(outcome.by.get())?)
            .bind(nanos(outcome.at)?)
            .bind(i64::from(outcome.went_back)),
        )
        .await?;
        Ok(())
    }

    /// The digests of the evidence given on an item.
    pub(super) async fn evidence_of(
        &mut self,
        project: i64,
        item: i64,
    ) -> StoreResult<BTreeSet<EvidenceDigest>> {
        let statement =
            sqlx::query("SELECT hash FROM item_evidence WHERE project_id = ?1 AND item_id = ?2")
                .bind(project)
                .bind(item);
        self.all(statement)
            .await?
            .iter()
            .map(|row| Fields::of(row, "item_evidence").parse("hash", EvidenceDigest::parse))
            .collect()
    }
}

#[async_trait]
impl ItemStateRows for SqliteTx {
    async fn item_state(
        &mut self,
        project: ProjectId,
        id: ItemId,
    ) -> StoreResult<Option<ItemState>> {
        let (project, id) = (int(project.get())?, int(id.get())?);
        let statement = sqlx::query(STATE).bind(project).bind(id);
        let Some(row) = self.optional(statement).await? else {
            return Ok(None);
        };
        let holds = self.holds_of(project, id).await?;
        let evidence = self.evidence_of(project, id).await?;
        state(&row, holds, evidence).map(Some)
    }

    async fn save_item_state(&mut self, project: ProjectId, item: &ItemState) -> StoreResult<()> {
        let (project, id) = (int(project.get())?, int(item.id.get())?);
        self.run(
            sqlx::query(
                "UPDATE items SET title = ?3, status = ?4, areas_hint = ?5, priority = ?6, \
                 severity = ?7, module = ?8, environment = ?9, work_type = ?10, summary = ?11, \
                 rank = ?12, stage = ?13, parent = ?14 WHERE project_id = ?1 AND id = ?2",
            )
            .bind(project)
            .bind(id)
            .bind(item.title.as_str().to_owned())
            .bind(name(&item.status)?)
            .bind(json(&item.areas_hint)?)
            .bind(i64::from(item.priority.get()))
            .bind(item.severity.as_ref().map(ToString::to_string))
            .bind(item.module.as_ref().map(|m| m.as_str().to_owned()))
            .bind(item.environment.as_ref().map(|e| e.as_str().to_owned()))
            .bind(item.work_type.as_ref().map(|w| w.as_str().to_owned()))
            .bind(item.summary.as_str().to_owned())
            .bind(item.rank.as_str().to_owned())
            .bind(item.stage.as_str())
            .bind(item.parent.map(|parent| int(parent.get())).transpose()?),
        )
        .await?;
        let kept = item
            .holds
            .iter()
            .map(|hold| int(hold.id.get()))
            .collect::<StoreResult<Vec<i64>>>()?;
        self.run(
            sqlx::query(
                "DELETE FROM item_holds WHERE project_id = ?1 AND item_id = ?2 \
                 AND id NOT IN (SELECT value FROM json_each(?3))",
            )
            .bind(project)
            .bind(id)
            .bind(json(&kept)?),
        )
        .await?;
        for hold in &item.holds {
            self.run(
                sqlx::query(
                    "INSERT INTO item_holds (project_id, id, item_id, kind, text, set_by, set_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                     ON CONFLICT (project_id, id) DO UPDATE SET kind = excluded.kind",
                )
                .bind(project)
                .bind(int(hold.id.get())?)
                .bind(id)
                .bind(json(&hold.kind)?)
                .bind(hold.text.as_str().to_owned())
                .bind(int(hold.set_by.get())?)
                .bind(nanos(hold.set_at)?),
            )
            .await?;
        }
        self.run(
            sqlx::query(
                "DELETE FROM item_labels WHERE project_id = ?1 AND item_id = ?2 \
                 AND label NOT IN (SELECT value FROM json_each(?3))",
            )
            .bind(project)
            .bind(id)
            .bind(json(&item.labels)?),
        )
        .await?;
        self.run(
            sqlx::query(
                "INSERT INTO item_labels (project_id, item_id, label) \
                 SELECT ?1, ?2, value FROM json_each(?3) WHERE true ON CONFLICT DO NOTHING",
            )
            .bind(project)
            .bind(id)
            .bind(json(&item.labels)?),
        )
        .await?;
        if let Some(outcome) = &item.qa {
            self.save_qa(project, id, outcome).await?;
        }
        Ok(())
    }

    async fn item_stage(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<Stage>> {
        let statement = sqlx::query("SELECT stage FROM items WHERE project_id = ?1 AND id = ?2")
            .bind(int(project.get())?)
            .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Fields::of(row, "items").parse("stage", Stage::parse))
            .transpose()
    }

    async fn set_item_stage(
        &mut self,
        project: ProjectId,
        id: ItemId,
        stage: Stage,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query("UPDATE items SET stage = ?3 WHERE project_id = ?1 AND id = ?2")
                .bind(int(project.get())?)
                .bind(int(id.get())?)
                .bind(stage.as_str()),
        )
        .await?;
        Ok(())
    }

    async fn mark_qa_went_back(&mut self, project: ProjectId, id: ItemId) -> StoreResult<()> {
        self.run(
            sqlx::query(
                "UPDATE item_qa SET qa_went_back = 1 WHERE project_id = ?1 AND item_id = ?2",
            )
            .bind(int(project.get())?)
            .bind(int(id.get())?),
        )
        .await?;
        Ok(())
    }

    async fn qa_outcomes_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, KeptQa>> {
        let statement = sqlx::query(concat!(
            "SELECT q.item_id, ",
            qa_columns!(),
            ", h.id, h.kind, h.text, h.set_by, h.set_at \
             FROM item_qa q LEFT JOIN item_holds h \
              ON h.project_id = q.project_id AND h.item_id = q.item_id AND h.id = q.qa_hold \
             WHERE q.project_id = ?1 AND q.item_id IN (SELECT value FROM json_each(?2))"
        ))
        .bind(int(project.get())?)
        .bind(item_ids(items)?);
        self.all(statement)
            .await?
            .iter()
            .filter_map(|row| Some((row, qa_outcome(row).transpose()?)))
            .map(|(row, outcome)| {
                let id = ItemId(Fields::of(row, "item_qa").number("item_id")?);
                let stands = Fields::of(row, "item_holds").opt_number("id")?.is_some();
                let kept = KeptQa {
                    outcome: outcome?,
                    waits: stands.then(|| hold(row)).transpose()?,
                };
                Ok((id, kept))
            })
            .collect()
    }
}
