//! The conflicts of the documents, and what the requests to change them did.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{DocumentConflictRows, StoreResult};
use yw_app::records::{ConflictFilter, DocumentSending};
use yw_domain::document::{ConflictEnd, ConflictState, ContentDigest, DocumentConflict, Editions};
use yw_domain::ids::{ConflictId, DocumentId, MemberId, ProjectId, VersionId};
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;

use crate::SqliteTx;
use crate::codec::{Fields, int, json, name, nanos, opt_nanos};
use crate::error::corrupt;

/// The columns of where a conflict stands.
#[derive(Default)]
struct StateColumns {
    editions: Option<String>,
    ending: Option<String>,
    settled_by: Option<i64>,
    settled_at: Option<i64>,
}

impl StateColumns {
    fn of(state: &ConflictState) -> StoreResult<Self> {
        Ok(match state {
            ConflictState::Open(editions) => Self {
                editions: Some(json(editions)?),
                ..Self::default()
            },
            ConflictState::Settled { end, by, at } => Self {
                editions: None,
                ending: Some(name(end)?),
                settled_by: Some(int(by.get())?),
                settled_at: opt_nanos(Some(*at))?,
            },
        })
    }
}

fn conflict(row: &SqliteRow) -> StoreResult<DocumentConflict> {
    let f = Fields::of(row, "document_conflicts");
    let state = match (
        f.opt_json::<Editions>("editions")?,
        f.opt_time("settled_at")?,
    ) {
        (Some(editions), None) => ConflictState::Open(editions),
        (None, Some(at)) => ConflictState::Settled {
            end: f.named::<ConflictEnd>("ending")?,
            by: MemberId(f.number("settled_by")?),
            at,
        },
        _ => return Err(f.bad("editions", "neither open nor settled")),
    };
    Ok(DocumentConflict {
        id: ConflictId(f.number("id")?),
        document: DocumentId(f.number("document_id")?),
        from: VersionId(f.number("made_from")?),
        against: VersionId(f.number("against")?),
        authors: f.json("authors")?,
        run: f.opt_parse("run", RunKey::parse)?,
        at: f.time("at")?,
        state,
    })
}

/// The read of a project's (`?1`) conflicts, up to the rest of its condition.
macro_rules! conflicts_where {
    ($condition:literal) => {
        concat!(
            "SELECT id, document_id, made_from, against, authors, run, at, editions, ending, \
             settled_by, settled_at FROM document_conflicts WHERE project_id = ?1 AND ",
            $condition
        )
    };
}

#[async_trait]
impl DocumentConflictRows for SqliteTx {
    async fn insert_conflict(
        &mut self,
        project: ProjectId,
        conflict: &DocumentConflict,
    ) -> StoreResult<()> {
        let state = StateColumns::of(&conflict.state)?;
        let statement = sqlx::query(
            "INSERT INTO document_conflicts (project_id, id, document_id, made_from, against, authors, \
             run, at, editions, ending, settled_by, settled_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )
        .bind(int(project.get())?)
        .bind(int(conflict.id.get())?)
        .bind(int(conflict.document.get())?)
        .bind(int(conflict.from.get())?)
        .bind(int(conflict.against.get())?)
        .bind(json(&conflict.authors)?)
        .bind(conflict.run.as_ref().map(RunKey::as_str))
        .bind(nanos(conflict.at)?)
        .bind(state.editions)
        .bind(state.ending)
        .bind(state.settled_by)
        .bind(state.settled_at);
        self.run(statement).await?;
        Ok(())
    }

    async fn update_conflict(
        &mut self,
        project: ProjectId,
        conflict: &DocumentConflict,
    ) -> StoreResult<()> {
        let state = StateColumns::of(&conflict.state)?;
        let statement = sqlx::query(
            "UPDATE document_conflicts SET editions = ?3, ending = ?4, settled_by = ?5, \
             settled_at = ?6 WHERE project_id = ?1 AND id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(conflict.id.get())?)
        .bind(state.editions)
        .bind(state.ending)
        .bind(state.settled_by)
        .bind(state.settled_at);
        match self.run(statement).await? {
            0 => Err(corrupt(
                "document_conflicts: the conflict to change is not stored",
            )),
            _ => Ok(()),
        }
    }

    async fn conflict(
        &mut self,
        project: ProjectId,
        id: ConflictId,
    ) -> StoreResult<Option<DocumentConflict>> {
        let statement = sqlx::query(conflicts_where!("id = ?2"));
        let (project, id) = (int(project.get())?, int(id.get())?);
        let row = self.optional(statement.bind(project).bind(id)).await?;
        row.as_ref().map(conflict).transpose()
    }

    async fn conflicts(
        &mut self,
        project: ProjectId,
        filter: ConflictFilter,
        after: Option<ConflictId>,
        most: u32,
    ) -> StoreResult<Vec<DocumentConflict>> {
        let of = filter.document.map(|document| int(document.get()));
        let statement = if filter.settled {
            sqlx::query(conflicts_where!(
                "id > ?2 AND (?3 IS NULL OR document_id = ?3) ORDER BY id LIMIT ?4"
            ))
        } else {
            sqlx::query(conflicts_where!(
                "settled_at IS NULL AND id > ?2 AND (?3 IS NULL OR document_id = ?3) \
                 ORDER BY id LIMIT ?4"
            ))
        };
        let statement = statement
            .bind(int(project.get())?)
            .bind(after.map_or(Ok(-1), |after| int(after.get()))?)
            .bind(of.transpose()?)
            .bind(most);
        self.all(statement).await?.iter().map(conflict).collect()
    }

    async fn conflicts_holding(
        &mut self,
        project: ProjectId,
        files: &BTreeSet<ContentDigest>,
    ) -> StoreResult<BTreeSet<ConflictId>> {
        let statement = sqlx::query(
            "SELECT id FROM document_conflicts WHERE project_id = ?1 AND settled_at IS NULL \
             AND editions ->> '$.kind' = 'file' \
             AND editions ->> '$.other' IN (SELECT value FROM json_each(?2))",
        );
        let statement = statement.bind(int(project.get())?).bind(json(files)?);
        let rows = self.all(statement).await?;
        let ids = rows.iter().map(|row| {
            let id = Fields::of(row, "document_conflicts").number("id")?;
            Ok(ConflictId(id))
        });
        ids.collect()
    }

    async fn insert_sending(
        &mut self,
        project: ProjectId,
        sending: &DocumentSending,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO document_sendings \
             (project_id, member_id, key, asked, document_id, version_id, conflicts) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(int(project.get())?)
        .bind(int(sending.by.get())?)
        .bind(sending.key.as_str())
        .bind(sending.asked.as_str())
        .bind(int(sending.document.get())?)
        .bind(int(sending.version.get())?)
        .bind(json(&sending.conflicts)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn sending(
        &mut self,
        project: ProjectId,
        by: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<DocumentSending>> {
        let statement = sqlx::query(
            "SELECT asked, document_id, version_id, conflicts FROM document_sendings \
             WHERE project_id = ?1 AND member_id = ?2 AND key = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(by.get())?)
        .bind(key.as_str());
        let row = self.optional(statement).await?;
        row.map(|row| {
            let f = Fields::of(&row, "document_sendings");
            Ok(DocumentSending {
                by,
                key: key.clone(),
                asked: f.parse("asked", ContentDigest::parse)?,
                document: DocumentId(f.number("document_id")?),
                version: VersionId(f.number("version_id")?),
                conflicts: f.json("conflicts")?,
            })
        })
        .transpose()
    }
}
