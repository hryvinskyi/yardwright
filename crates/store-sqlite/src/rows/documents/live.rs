//! The documents that several people write into at the same time.

use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{LiveDocumentRows, StoreResult};
use yw_app::records::{LiveDue, LiveEdit, LiveMark, LiveState};
use yw_domain::ids::{DocumentId, MemberId, ProjectId, VersionId};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos};
use crate::error::corrupt;

/// The tables, as a fault in one of their rows names them.
const LIVE: &str = "document_live";
const EDITS: &str = "document_live_edits";

fn mark(row: &SqliteRow) -> StoreResult<LiveMark> {
    let f = Fields::of(row, LIVE);
    Ok(LiveMark {
        lineage: f.number("lineage")?,
        through: VersionId(f.number("through")?),
        gathered: f.number("gathered")?,
        writer: f.number("writer")?,
    })
}

fn blob(row: &SqliteRow, table: &str, column: &str) -> StoreResult<Vec<u8>> {
    row.try_get(column)
        .map_err(|error| corrupt(format!("{table}.{column}: {error}")))
}

fn edit(row: &SqliteRow) -> StoreResult<LiveEdit> {
    let f = Fields::of(row, EDITS);
    Ok(LiveEdit {
        number: f.number("number")?,
        by: MemberId(f.number("member_id")?),
        at: f.time("at")?,
        change: blob(row, EDITS, "change")?,
    })
}

#[async_trait]
impl LiveDocumentRows for SqliteTx {
    async fn live_mark(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<LiveMark>> {
        let statement = sqlx::query(
            "SELECT lineage, through, gathered, writer FROM document_live \
             WHERE project_id = ?1 AND document_id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?);
        let row = self.optional(statement).await?;
        row.as_ref().map(mark).transpose()
    }

    async fn live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<LiveState>> {
        let statement = sqlx::query(
            "SELECT lineage, through, gathered, writer, state FROM document_live \
             WHERE project_id = ?1 AND document_id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?);
        let Some(row) = self.optional(statement).await? else {
            return Ok(None);
        };
        Ok(Some(LiveState {
            mark: mark(&row)?,
            state: blob(&row, LIVE, "state")?,
        }))
    }

    async fn put_live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        state: &LiveState,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO document_live \
             (project_id, document_id, lineage, through, gathered, writer, state) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT (project_id, document_id) DO UPDATE SET lineage = ?3, through = ?4, \
             gathered = ?5, writer = ?6, state = ?7",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?)
        .bind(int(state.mark.lineage)?)
        .bind(int(state.mark.through.get())?)
        .bind(int(state.mark.gathered)?)
        .bind(int(state.mark.writer)?)
        .bind(state.state.as_slice());
        self.run(statement).await?;
        Ok(())
    }

    async fn live_edits(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Vec<LiveEdit>> {
        let statement = sqlx::query(
            "SELECT number, member_id, at, change FROM document_live_edits \
             WHERE project_id = ?1 AND document_id = ?2 ORDER BY number",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?);
        let rows = self.all(statement).await?;
        rows.iter().map(edit).collect()
    }

    async fn last_live_edit(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<u64>> {
        let statement = sqlx::query(
            "SELECT number FROM document_live_edits \
             WHERE project_id = ?1 AND document_id = ?2 ORDER BY number DESC LIMIT 1",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?);
        let row = self.optional(statement).await?;
        row.map(|row| Fields::of(&row, EDITS).number("number"))
            .transpose()
    }

    async fn insert_live_edit(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        edit: LiveEdit,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO document_live_edits \
             (project_id, document_id, number, member_id, at, change) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?)
        .bind(int(edit.number)?)
        .bind(int(edit.by.get())?)
        .bind(nanos(edit.at)?)
        .bind(edit.change);
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<()> {
        for statement in [
            "DELETE FROM document_live_edits WHERE project_id = ?1 AND document_id = ?2",
            "DELETE FROM document_live WHERE project_id = ?1 AND document_id = ?2",
        ] {
            let statement = sqlx::query(statement)
                .bind(int(project.get())?)
                .bind(int(document.get())?);
            self.run(statement).await?;
        }
        Ok(())
    }

    async fn delete_live_edits(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        through: u64,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM document_live_edits \
             WHERE project_id = ?1 AND document_id = ?2 AND number <= ?3",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?)
        .bind(int(through)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn documents_written_live(&mut self, project: ProjectId) -> StoreResult<Vec<DocumentId>> {
        let statement = sqlx::query(
            "SELECT DISTINCT document_id FROM document_live_edits \
             WHERE project_id = ?1 ORDER BY document_id",
        );
        let rows = self.all(statement.bind(int(project.get())?)).await?;
        let ids = rows.iter();
        ids.map(|row| Ok(DocumentId(Fields::of(row, EDITS).number("document_id")?)))
            .collect()
    }

    async fn live_documents_due(
        &mut self,
        due: LiveDue,
    ) -> StoreResult<Vec<(ProjectId, DocumentId)>> {
        let statement = sqlx::query(concat!(
            "SELECT project_id, document_id FROM document_live_edits WHERE project_id NOT IN ",
            closed_projects!(),
            " GROUP BY project_id, document_id \
             HAVING MAX(at) <= ?1 OR MIN(at) <= ?2 OR COUNT(*) > ?3 OR SUM(length(change)) > ?4 \
             ORDER BY project_id, document_id"
        ))
        .bind(nanos(due.quiet_since)?)
        .bind(nanos(due.begun_by)?)
        .bind(int(due.more_than)?)
        .bind(int(due.longer_than)?);
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                let f = Fields::of(row, EDITS);
                let project = ProjectId(f.number("project_id")?);
                Ok((project, DocumentId(f.number("document_id")?)))
            })
            .collect()
    }
}
