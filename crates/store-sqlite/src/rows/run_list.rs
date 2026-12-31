//! The managed runs as the list of them needs them.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{RunListRows, StoreResult};
use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::item::ExternalRef;
use yw_domain::run::listing::{NamedItem, RunBrief, RunLine};
use yw_domain::run::turn::{RunStands, RunTurn};
use yw_domain::run::{RunKey, RunState};

use super::run_marks::marks_but_the_note;
use super::runs::{machine, standing};
use crate::SqliteTx;
use crate::codec::{Fields, int, json};

const RUNS: &str = "runs";
const LINES: &str = "runs with run_marks";
const ITEMS: &str = "run_items with items";

/// Reads the lines. A row of `runs` holds stories too, so of `runs` this takes only what the index
/// `runs_by_member` holds.
macro_rules! lines_of {
    ($whose:literal) => {
        concat!(
            "SELECT r.run, r.member_id, r.state, r.held_up, r.turned_seq, r.started_at, \
             r.reported_at, r.machine, r.host, m.name, COALESCE(m.pinned, 0) AS pinned, m.archived_seq, \
             COALESCE(m.seen_seq, 0) AS seen_seq, m.session_names \
             FROM runs r LEFT JOIN run_marks m ON m.project_id = r.project_id AND m.run = r.run \
             WHERE r.project_id = ?1",
            $whose
        )
    };
}

/// Reads the items of the runs that `$which` picks from.
macro_rules! items_of {
    ($which:literal) => {
        concat!(
            "SELECT w.run, i.id, i.title, i.external_ref FROM run_items w \
             JOIN items i ON i.project_id = w.project_id AND i.id = w.item_id ",
            $which,
            " ORDER BY w.run, w.position"
        )
    };
}

fn line(row: &SqliteRow) -> StoreResult<RunLine> {
    let f = Fields::of(row, LINES);
    Ok(RunLine {
        run: f.parse("run", RunKey::parse)?,
        member: MemberId(f.number("member_id")?),
        turn: RunTurn {
            stands: RunStands::of(f.parse("state", RunState::parse)?, f.flag("held_up")?),
            seq: f.number("turned_seq")?,
        },
        started_at: f.time("started_at")?,
        reported_at: f.time("reported_at")?,
        machine: machine(&f)?,
        marks: marks_but_the_note(&f)?,
        items: Vec::new(),
    })
}

fn named_items(rows: &[SqliteRow]) -> StoreResult<BTreeMap<RunKey, Vec<NamedItem>>> {
    let mut found: BTreeMap<RunKey, Vec<NamedItem>> = BTreeMap::new();
    for row in rows {
        let f = Fields::of(row, ITEMS);
        let items = found.entry(f.parse("run", RunKey::parse)?).or_default();
        items.push(NamedItem {
            id: ItemId(f.number("id")?),
            title: f.text("title")?,
            reference: f.opt_parse("external_ref", ExternalRef::parse)?,
        });
    }
    Ok(found)
}

#[async_trait]
impl RunListRows for SqliteTx {
    async fn run_lines(
        &mut self,
        project: ProjectId,
        member: Option<MemberId>,
    ) -> StoreResult<Vec<RunLine>> {
        let statement = match member {
            Some(member) => sqlx::query(lines_of!(" AND r.member_id = ?2"))
                .bind(int(project.get())?)
                .bind(int(member.get())?),
            None => sqlx::query(lines_of!("")).bind(int(project.get())?),
        };
        self.all(statement).await?.iter().map(line).collect()
    }

    async fn items_of_run_lines(
        &mut self,
        project: ProjectId,
        member: Option<MemberId>,
    ) -> StoreResult<BTreeMap<RunKey, Vec<NamedItem>>> {
        let statement = match member {
            Some(member) => sqlx::query(items_of!(
                "JOIN runs r ON r.project_id = w.project_id AND r.run = w.run \
                 WHERE w.project_id = ?1 AND r.member_id = ?2"
            ))
            .bind(int(project.get())?)
            .bind(int(member.get())?),
            None => sqlx::query(items_of!("WHERE w.project_id = ?1")).bind(int(project.get())?),
        };
        named_items(&self.all(statement).await?)
    }

    async fn run_briefs(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, RunBrief>> {
        let statement = sqlx::query(items_of!(
            "WHERE w.project_id = ?1 AND w.run IN (SELECT value FROM json_each(?2))"
        ))
        .bind(int(project.get())?)
        .bind(json(runs)?);
        let mut items = named_items(&self.all(statement).await?)?;
        let statement = sqlx::query(
            "SELECT run, state, held_up, round, checks_passed, checks_total, pipeline FROM runs \
             WHERE project_id = ?1 AND run IN (SELECT value FROM json_each(?2))",
        )
        .bind(int(project.get())?)
        .bind(json(runs)?);
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                let f = Fields::of(row, RUNS);
                let run = f.parse("run", RunKey::parse)?;
                let brief = RunBrief {
                    standing: standing(&f)?,
                    pipeline: f.opt_json("pipeline")?,
                    items: items.remove(&run).unwrap_or_default(),
                };
                Ok((run, brief))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::{Connection, SqliteConnection};

    use crate::SqliteStore;

    #[tokio::test]
    async fn the_runs_are_listed_from_their_index_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yw.db");
        SqliteStore::open(&path).await.unwrap().close().await;
        let options = SqliteConnectOptions::new().filename(&path);
        let mut connection = SqliteConnection::connect_with(&options).await.unwrap();
        for (statement, searched) in [
            (
                concat!("EXPLAIN QUERY PLAN ", lines_of!(" AND r.member_id = ?2")),
                "(project_id=? AND member_id=?)",
            ),
            (
                concat!("EXPLAIN QUERY PLAN ", lines_of!("")),
                "(project_id=?)",
            ),
        ] {
            let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(statement)
                .fetch_all(&mut connection)
                .await
                .unwrap();
            let plan: Vec<String> = steps.into_iter().map(|step| step.3).collect();
            let covered = format!("SEARCH r USING COVERING INDEX runs_by_member {searched}");
            assert!(plan.contains(&covered), "{plan:?}");
        }
    }
}
