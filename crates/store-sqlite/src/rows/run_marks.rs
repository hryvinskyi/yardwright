//! What members keep of their managed runs.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_app::ports::{RunMarkRows, StoreResult};
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::run::RunKey;
use yw_domain::run::marks::{RunMarks, RunName, RunNote};

use crate::SqliteTx;
use crate::codec::{Fields, int, json};

const MARKS: &str = "run_marks";

/// The marks of a row that has these columns of `run_marks`, without the note.
pub(super) fn marks_but_the_note(f: &Fields<'_>) -> StoreResult<RunMarks> {
    Ok(RunMarks {
        name: f.opt_parse("name", RunName::parse)?,
        session_names: f.opt_json("session_names")?.unwrap_or_default(),
        note: None,
        pinned: f.flag("pinned")?,
        archived_seq: f.opt_number("archived_seq")?,
        seen_seq: f.number("seen_seq")?,
    })
}

#[async_trait]
impl RunMarkRows for SqliteTx {
    async fn run_marks(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, RunMarks>> {
        let statement = sqlx::query(
            "SELECT run, name, note, pinned, archived_seq, seen_seq, session_names FROM run_marks \
             WHERE project_id = ?1 AND run IN (SELECT value FROM json_each(?2))",
        )
        .bind(int(project.get())?)
        .bind(json(runs)?);
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                let f = Fields::of(row, MARKS);
                let marks = RunMarks {
                    note: f.opt_parse("note", RunNote::parse)?,
                    ..marks_but_the_note(&f)?
                };
                Ok((f.parse("run", RunKey::parse)?, marks))
            })
            .collect()
    }

    async fn save_run_marks(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        marks: &RunMarks,
    ) -> StoreResult<()> {
        let names = Some(&marks.session_names).filter(|names| !names.all().is_empty());
        let statement = sqlx::query(
            "INSERT INTO run_marks \
             (project_id, run, name, note, pinned, archived_seq, seen_seq, session_names) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
             ON CONFLICT (project_id, run) DO UPDATE SET name = excluded.name, \
             note = excluded.note, pinned = excluded.pinned, \
             archived_seq = excluded.archived_seq, seen_seq = excluded.seen_seq, \
             session_names = excluded.session_names",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(marks.name.as_ref().map(RunName::as_str))
        .bind(marks.note.as_ref().map(RunNote::as_str))
        .bind(i64::from(marks.pinned))
        .bind(marks.archived_seq.map(int).transpose()?)
        .bind(int(marks.seen_seq)?)
        .bind(names.map(json).transpose()?);
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_run_notes_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE run_marks SET note = NULL, session_names = NULL WHERE project_id = ?1 \
             AND (note IS NOT NULL OR session_names IS NOT NULL) \
             AND run IN (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.run(statement).await?;
        Ok(())
    }
}
