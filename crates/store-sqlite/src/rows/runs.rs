//! The managed runs members' machines reported, with the items each works on.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{RunRows, StoreResult};
use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::report::MachineId;
use yw_domain::retention::StepsPast;
use yw_domain::run::changes::ChangedSoFar;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::{
    ChecksTally, KeptRun, KeptSteps, RunItem, RunItems, RunKey, RunReason, RunReport, RunStanding,
    RunState,
};

use yw_domain::session::HostName;

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos, opt_nanos};

const RUNS: &str = "runs";
const ITEMS: &str = "run_items";

/// The columns of a run, in every statement that reads one.
macro_rules! run_columns {
    () => {
        "run, member_id, seq, state, held_up, round, checks_passed, checks_total, reason, \
         machine, host, spending, story, pipeline, started_at, reported_at, ended_at, \
         steps_through, steps_weight, steps_full, \
         steps_through > 0 AND NOT EXISTS (SELECT 1 FROM run_steps s \
         WHERE s.project_id = runs.project_id AND s.run = runs.run) AS steps_removed, \
         (SELECT json_object('told', c.told, 'files', c.files, 'added', c.added, \
         'removed', c.removed) FROM run_changes c \
         WHERE c.project_id = runs.project_id AND c.run = runs.run) AS changed"
    };
}

fn checks(f: &Fields<'_>) -> StoreResult<Option<ChecksTally>> {
    let count = |column: &str| -> StoreResult<Option<u32>> {
        f.opt_number(column)?
            .map(|count| u32::try_from(count).map_err(|error| f.bad(column, error)))
            .transpose()
    };
    match (count("checks_passed")?, count("checks_total")?) {
        (Some(passed), Some(total)) => ChecksTally::new(passed, total)
            .map(Some)
            .map_err(|error| f.bad("checks_total", error)),
        (None, None) => Ok(None),
        _ => Err(f.bad("checks_total", "a tally is two numbers")),
    }
}

fn machine(f: &Fields<'_>) -> StoreResult<Option<RunMachine>> {
    match (
        f.opt_parse("machine", MachineId::parse)?,
        f.opt_parse("host", HostName::parse)?,
    ) {
        (Some(id), Some(host)) => Ok(Some(RunMachine { id, host })),
        (None, None) => Ok(None),
        _ => Err(f.bad("host", "a machine is an id and a name")),
    }
}

/// The run of a row of `runs`, given the items it works on.
fn kept(row: &SqliteRow, items: Vec<RunItem>) -> StoreResult<KeptRun> {
    let f = Fields::of(row, RUNS);
    let round = f.number("round")?;
    Ok(KeptRun {
        run: f.parse("run", RunKey::parse)?,
        member: MemberId(f.number("member_id")?),
        report: RunReport {
            seq: f.number("seq")?,
            standing: RunStanding {
                state: f.parse("state", RunState::parse)?,
                held_up: f.flag("held_up")?,
                round: u32::try_from(round).map_err(|error| f.bad("round", error))?,
                checks: checks(&f)?,
            },
            reason: f.opt_parse("reason", RunReason::parse)?,
            items: RunItems::new(items).map_err(|error| f.bad("run", error))?,
            machine: machine(&f)?,
            spending: f.opt_json("spending")?,
            story: f.opt_json("story")?,
            pipeline: f.opt_json("pipeline")?,
        },
        started_at: f.time("started_at")?,
        reported_at: f.time("reported_at")?,
        ended_at: f.opt_time("ended_at")?,
        steps: KeptSteps {
            through: f.number("steps_through")?,
            weight: f.number("steps_weight")?,
            full: f.flag("steps_full")?,
            removed: f.flag("steps_removed")?,
        },
        changed: f.opt_json::<ChangedSoFar>("changed")?,
    })
}

impl SqliteTx {
    /// The items of each of `runs`, in the order the run names them.
    async fn items_of_runs(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<String>,
    ) -> StoreResult<BTreeMap<String, Vec<RunItem>>> {
        let statement = sqlx::query(
            "SELECT run, item_id, claimed_at FROM run_items \
             WHERE project_id = ?1 AND run IN (SELECT value FROM json_each(?2)) \
             ORDER BY run, position",
        )
        .bind(int(project.get())?)
        .bind(json(runs)?);
        let mut found: BTreeMap<String, Vec<RunItem>> = BTreeMap::new();
        for row in &self.all(statement).await? {
            let f = Fields::of(row, ITEMS);
            found.entry(f.text("run")?).or_default().push(RunItem {
                item: ItemId(f.number("item_id")?),
                claimed_at: f.opt_time("claimed_at")?,
            });
        }
        Ok(found)
    }

    /// The runs of these rows of `runs`, in their order.
    async fn runs_of(
        &mut self,
        project: ProjectId,
        rows: &[SqliteRow],
    ) -> StoreResult<Vec<KeptRun>> {
        let keys = rows
            .iter()
            .map(|row| Fields::of(row, RUNS).text("run"))
            .collect::<StoreResult<Vec<_>>>()?;
        let named = keys.iter().cloned().collect();
        let mut items = self.items_of_runs(project, &named).await?;
        rows.iter()
            .zip(keys)
            .map(|(row, key)| kept(row, items.remove(&key).unwrap_or_default()))
            .collect()
    }
}

#[async_trait]
impl RunRows for SqliteTx {
    async fn reported_run(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<KeptRun>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            run_columns!(),
            " FROM runs WHERE project_id = ?1 AND run = ?2"
        ))
        .bind(int(project.get())?)
        .bind(run.as_str());
        let rows: Vec<_> = self.optional(statement).await?.into_iter().collect();
        Ok(self.runs_of(project, &rows).await?.pop())
    }

    async fn save_reported_run(&mut self, project: ProjectId, run: &KeptRun) -> StoreResult<()> {
        let standing = &run.report.standing;
        let machine = run.report.machine.as_ref();
        let statement = sqlx::query(
            "INSERT INTO runs (project_id, run, member_id, seq, state, held_up, round, \
             checks_passed, checks_total, reason, started_at, reported_at, ended_at, \
             steps_through, steps_weight, steps_full, machine, host, spending, story, \
             pipeline) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, \
             ?17, ?18, ?19, ?20, ?21) \
             ON CONFLICT (project_id, run) DO UPDATE SET member_id = excluded.member_id, \
             seq = excluded.seq, state = excluded.state, held_up = excluded.held_up, \
             round = excluded.round, checks_passed = excluded.checks_passed, \
             checks_total = excluded.checks_total, reason = excluded.reason, \
             started_at = excluded.started_at, reported_at = excluded.reported_at, \
             ended_at = excluded.ended_at, steps_through = excluded.steps_through, \
             steps_weight = excluded.steps_weight, steps_full = excluded.steps_full, \
             machine = excluded.machine, host = excluded.host, spending = excluded.spending, \
             story = excluded.story, pipeline = excluded.pipeline",
        )
        .bind(int(project.get())?)
        .bind(run.run.as_str())
        .bind(int(run.member.get())?)
        .bind(int(run.report.seq)?)
        .bind(standing.state.name())
        .bind(i64::from(standing.held_up))
        .bind(i64::from(standing.round))
        .bind(standing.checks.map(|checks| i64::from(checks.passed())))
        .bind(standing.checks.map(|checks| i64::from(checks.total())))
        .bind(run.report.reason.as_ref().map(RunReason::as_str))
        .bind(nanos(run.started_at)?)
        .bind(nanos(run.reported_at)?)
        .bind(opt_nanos(run.ended_at)?)
        .bind(int(run.steps.through)?)
        .bind(int(run.steps.weight)?)
        .bind(i64::from(run.steps.full))
        .bind(machine.map(|machine| machine.id.as_str()))
        .bind(machine.map(|machine| machine.host.as_str()))
        .bind(run.report.spending.as_ref().map(json).transpose()?)
        .bind(run.report.story.as_ref().map(json).transpose()?)
        .bind(run.report.pipeline.as_ref().map(json).transpose()?);
        self.run(statement).await?;
        let gone = sqlx::query("DELETE FROM run_items WHERE project_id = ?1 AND run = ?2")
            .bind(int(project.get())?)
            .bind(run.run.as_str());
        self.run(gone).await?;
        for (position, item) in (0_i64..).zip(run.report.items.all()) {
            let statement = sqlx::query(
                "INSERT INTO run_items (project_id, run, position, item_id, claimed_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .bind(int(project.get())?)
            .bind(run.run.as_str())
            .bind(position)
            .bind(int(item.item.get())?)
            .bind(opt_nanos(item.claimed_at)?);
            self.run(statement).await?;
        }
        Ok(())
    }

    async fn runs_on_items(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<Vec<KeptRun>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            run_columns!(),
            " FROM runs WHERE project_id = ?1 AND run IN \
             (SELECT i.run FROM json_each(?2) AS asked \
              JOIN run_items i ON i.project_id = ?1 AND i.item_id = asked.value) \
             ORDER BY started_at DESC, run"
        ))
        .bind(int(project.get())?)
        .bind(json(items)?);
        let rows = self.all(statement).await?;
        self.runs_of(project, &rows).await
    }

    async fn delete_old_run_steps(
        &mut self,
        project: ProjectId,
        past: &StepsPast,
        most: u32,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "SELECT run FROM runs WHERE project_id = ?1 \
             AND (ended_at < ?2 OR (ended_at IS NULL AND reported_at < ?3)) \
             AND (EXISTS (SELECT 1 FROM run_steps s \
                          WHERE s.project_id = runs.project_id AND s.run = runs.run) \
                  OR EXISTS (SELECT 1 FROM run_changes c \
                             WHERE c.project_id = runs.project_id AND c.run = runs.run) \
                  OR EXISTS (SELECT 1 FROM run_pictures p \
                             WHERE p.project_id = runs.project_id AND p.run = runs.run \
                             AND p.missing IS NULL) \
                  OR EXISTS (SELECT 1 FROM run_words w \
                             WHERE w.project_id = runs.project_id AND w.run = runs.run \
                             AND (runs.ended_at IS NOT NULL OR w.said_at < ?3))) \
             ORDER BY run LIMIT ?4",
        )
        .bind(int(project.get())?)
        .bind(nanos(past.ended)?)
        .bind(nanos(past.silent)?)
        .bind(i64::from(most));
        let runs = self.all(statement).await?;
        for row in &runs {
            let run = Fields::of(row, RUNS).text("run")?;
            for gone in [
                "DELETE FROM run_steps WHERE project_id = ?1 AND run = ?2",
                "DELETE FROM run_changes WHERE project_id = ?1 AND run = ?2",
                "UPDATE run_pictures SET content = NULL, missing = 'old' \
                 WHERE project_id = ?1 AND run = ?2 AND missing IS NULL",
            ] {
                let gone = sqlx::query(gone)
                    .bind(int(project.get())?)
                    .bind(run.clone());
                self.run(gone).await?;
            }
            let words = sqlx::query(
                "DELETE FROM run_words WHERE project_id = ?1 AND run = ?2 AND (said_at < ?3 \
                 OR EXISTS (SELECT 1 FROM runs r WHERE r.project_id = ?1 AND r.run = ?2 \
                            AND r.ended_at IS NOT NULL))",
            )
            .bind(int(project.get())?)
            .bind(run)
            .bind(nanos(past.silent)?);
            self.run(words).await?;
        }
        Ok(u64::try_from(runs.len()).unwrap_or(u64::MAX))
    }

    async fn delete_run_steps_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        for gone in [
            "DELETE FROM run_steps WHERE project_id = ?1 AND run IN \
             (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
            "DELETE FROM run_words WHERE project_id = ?1 AND run IN \
             (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
            "DELETE FROM run_changes WHERE project_id = ?1 AND run IN \
             (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
            "DELETE FROM run_pictures WHERE project_id = ?1 AND run IN \
             (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2 \
              AND json_extract(story, '$.shared') IS NOT 1)",
            "UPDATE runs SET story = NULL WHERE project_id = ?1 AND member_id = ?2 \
             AND json_extract(story, '$.shared') IS NOT 1",
        ] {
            let gone = sqlx::query(gone)
                .bind(int(project.get())?)
                .bind(int(member.get())?);
            self.run(gone).await?;
        }
        Ok(())
    }
}
