//! The versions of the documents, and the files they hold.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{DocumentVersionRows, StoreError, StoreResult};
use yw_app::records::VersionContent;
use yw_domain::document::{ContentDigest, DocumentPath, DocumentVersion};
use yw_domain::ids::{DocumentId, ProjectId, VersionId};
use yw_domain::run::RunKey;

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos};
use crate::error::{corrupt, unstorable};

/// The table, as a fault in one of its rows names it.
const VERSIONS: &str = "document_versions";

/// What [`version_columns!`] reads.
pub(super) fn version(row: &SqliteRow) -> StoreResult<DocumentVersion> {
    let f = Fields::prefixed(row, VERSIONS, "version_");
    Ok(DocumentVersion {
        id: VersionId(f.number("id")?),
        document: DocumentId(f.number("document_id")?),
        previous: f.opt_number("previous")?.map(VersionId),
        path: f.parse("path", DocumentPath::parse)?,
        authors: f.json("authors")?,
        run: f.opt_parse("run", RunKey::parse)?,
        cause: f.json("cause")?,
        at: f.time("at")?,
        content: f.opt_parse("content", ContentDigest::parse)?,
        size: f.number("size")?,
        was_straightened: f.flag("was_straightened")?,
    })
}

/// The latest version of a document, and its place among them.
struct Last {
    id: i64,
    ordinal: i64,
}

impl SqliteTx {
    async fn last_of(&mut self, project: i64, document: i64) -> StoreResult<Option<Last>> {
        let statement = sqlx::query(
            "SELECT id, ordinal FROM document_versions \
             WHERE project_id = ?1 AND document_id = ?2 ORDER BY ordinal DESC LIMIT 1",
        );
        let row = self
            .optional(statement.bind(project).bind(document))
            .await?;
        row.map(|row| {
            let f = Fields::of(&row, VERSIONS);
            Ok(Last {
                id: f.int("id")?,
                ordinal: f.int("ordinal")?,
            })
        })
        .transpose()
    }

    async fn keep_file(
        &mut self,
        project: i64,
        digest: &ContentDigest,
        content: Vec<u8>,
    ) -> StoreResult<()> {
        let size = i64::try_from(content.len()).map_err(|_| unstorable("a file of that size"))?;
        let statement = sqlx::query(
            "INSERT INTO document_files (project_id, digest, size, content) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
        )
        .bind(project)
        .bind(digest.as_str())
        .bind(size)
        .bind(content);
        self.run(statement).await?;
        Ok(())
    }
}

#[async_trait]
impl DocumentVersionRows for SqliteTx {
    async fn last_version(&mut self, project: ProjectId) -> StoreResult<Option<VersionId>> {
        let statement =
            sqlx::query("SELECT MAX(id) AS id FROM document_versions WHERE project_id = ?1");
        let row = self.one(statement.bind(int(project.get())?)).await?;
        let id = Fields::of(&row, VERSIONS).opt_number("id")?;
        Ok(id.map(VersionId))
    }

    async fn insert_version(
        &mut self,
        project: ProjectId,
        version: &DocumentVersion,
        content: VersionContent,
    ) -> StoreResult<()> {
        let project = int(project.get())?;
        let document = int(version.document.get())?;
        let last = self.last_of(project, document).await?;
        let previous = version.previous.map(|previous| int(previous.get()));
        if previous.transpose()? != last.as_ref().map(|last| last.id) {
            return Err(StoreError::Duplicate);
        }
        let ordinal = last.map_or(1, |last| last.ordinal + 1);
        let statement = sqlx::query(
            "INSERT INTO document_versions (project_id, id, document_id, ordinal, path, authors, run, \
             cause, at, content, size, was_straightened) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )
        .bind(project)
        .bind(int(version.id.get())?)
        .bind(document)
        .bind(ordinal)
        .bind(version.path.as_str())
        .bind(json(&version.authors)?)
        .bind(version.run.as_ref().map(RunKey::as_str))
        .bind(json(&version.cause)?)
        .bind(nanos(version.at)?)
        .bind(version.content.as_ref().map(ContentDigest::as_str))
        .bind(int(version.size)?)
        .bind(version.was_straightened);
        self.run(statement).await?;
        match content {
            VersionContent::Text(text) => self.insert_text(project, document, ordinal, text).await,
            VersionContent::File(file) => {
                let digest = version.content.as_ref();
                let digest = digest.ok_or_else(|| unstorable("a file without its digest"))?;
                self.keep_file(project, digest, file).await
            }
            VersionContent::AsBefore => self.copy_text(project, document, ordinal).await,
        }
    }

    async fn version(
        &mut self,
        project: ProjectId,
        id: VersionId,
    ) -> StoreResult<Option<DocumentVersion>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            version_columns!(),
            " FROM document_versions v WHERE v.project_id = ?1 AND v.id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        let row = self.optional(statement).await?;
        row.as_ref().map(version).transpose()
    }

    async fn versions_of(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        before: Option<VersionId>,
        most: u32,
    ) -> StoreResult<Vec<DocumentVersion>> {
        let before = before.map(|before| int(before.get())).transpose()?;
        let statement = sqlx::query(concat!(
            "SELECT ",
            version_columns!(),
            " FROM document_versions v WHERE v.project_id = ?1 AND v.document_id = ?2 \
             AND (?3 IS NULL OR v.id < ?3) ORDER BY v.ordinal DESC LIMIT ?4"
        ))
        .bind(int(project.get())?)
        .bind(int(document.get())?)
        .bind(before)
        .bind(most);
        self.all(statement).await?.iter().map(version).collect()
    }

    async fn version_text(
        &mut self,
        project: ProjectId,
        id: VersionId,
    ) -> StoreResult<Option<String>> {
        let project = int(project.get())?;
        let statement = sqlx::query(
            "SELECT document_id, ordinal, content FROM document_versions \
             WHERE project_id = ?1 AND id = ?2",
        );
        let row = self
            .optional(statement.bind(project).bind(int(id.get())?))
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let f = Fields::of(&row, VERSIONS);
        let Some(digest) = f.opt_parse("content", ContentDigest::parse)? else {
            return Ok(None);
        };
        let (document, ordinal) = (f.int("document_id")?, f.int("ordinal")?);
        let text = self.text_at(project, document, ordinal).await?;
        if text
            .as_deref()
            .is_some_and(|text| super::texts::digest_of(text) != digest)
        {
            return Err(corrupt(
                "document_texts: a text is not the one its version had",
            ));
        }
        Ok(text)
    }

    async fn keep_document_file(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
        content: Vec<u8>,
    ) -> StoreResult<()> {
        self.keep_file(int(project.get())?, digest, content).await
    }

    async fn document_file(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
    ) -> StoreResult<Option<Vec<u8>>> {
        let statement =
            sqlx::query("SELECT content FROM document_files WHERE project_id = ?1 AND digest = ?2")
                .bind(int(project.get())?)
                .bind(digest.as_str());
        let row = self.optional(statement).await?;
        row.map(|row| {
            row.try_get("content")
                .map_err(|error| corrupt(format!("document_files.content: {error}")))
        })
        .transpose()
    }

    async fn drop_unheld_files(
        &mut self,
        project: ProjectId,
        digests: &BTreeSet<ContentDigest>,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM document_files AS f WHERE f.project_id = ?1 \
             AND f.digest IN (SELECT value FROM json_each(?2)) \
             AND NOT EXISTS (SELECT 1 FROM document_versions v \
                 WHERE v.project_id = f.project_id AND v.content = f.digest) \
             AND NOT EXISTS (SELECT 1 FROM document_conflicts c \
                 WHERE c.project_id = f.project_id AND c.settled_at IS NULL \
                 AND c.editions ->> '$.kind' = 'file' AND c.editions ->> '$.other' = f.digest)",
        );
        let (project, digests) = (int(project.get())?, json(digests)?);
        self.run(statement.bind(project).bind(digests)).await?;
        Ok(())
    }

    async fn versions_holding(
        &mut self,
        project: ProjectId,
        digest: &ContentDigest,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "SELECT COUNT(*) AS count FROM document_versions WHERE project_id = ?1 AND content = ?2",
        )
        .bind(int(project.get())?)
        .bind(digest.as_str());
        let row = self.one(statement).await?;
        Fields::of(&row, VERSIONS).number("count")
    }

    async fn has_held(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        digest: &ContentDigest,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "SELECT 1 FROM document_versions \
             WHERE project_id = ?1 AND content = ?2 AND document_id = ?3 LIMIT 1",
        )
        .bind(int(project.get())?)
        .bind(digest.as_str())
        .bind(int(document.get())?);
        Ok(self.optional(statement).await?.is_some())
    }

    async fn erase_contents(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        versions: &BTreeSet<VersionId>,
    ) -> StoreResult<()> {
        let (project, document) = (int(project.get())?, int(document.get())?);
        let Some(last) = self.last_of(project, document).await? else {
            return Ok(());
        };
        let asked = versions
            .iter()
            .map(|version| int(version.get()))
            .collect::<StoreResult<Vec<i64>>>()?;
        let statement = sqlx::query(
            "UPDATE document_versions SET content = NULL \
             WHERE project_id = ?1 AND document_id = ?2 AND id != ?3 \
             AND id IN (SELECT value FROM json_each(?4)) RETURNING id, ordinal",
        )
        .bind(project)
        .bind(document)
        .bind(last.id)
        .bind(json(&asked)?);
        let rows = self.all(statement).await?;
        let (mut erased, mut ordinals) = (Vec::new(), BTreeSet::new());
        for row in &rows {
            let f = Fields::of(row, VERSIONS);
            erased.push(f.int("id")?);
            ordinals.insert(f.int("ordinal")?);
        }
        let sendings = sqlx::query(
            "DELETE FROM document_sendings WHERE project_id = ?1 AND document_id = ?2 \
             AND version_id IN (SELECT value FROM json_each(?3))",
        );
        let sendings = sendings.bind(project).bind(document).bind(json(&erased)?);
        self.run(sendings).await?;
        self.erase_texts(project, document, &ordinals).await
    }
}
