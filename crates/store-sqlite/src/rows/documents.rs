//! The documents of a project, where they lie and where they lay.

/// The columns of a version `v`, under the names that [`versions::version`] reads.
macro_rules! version_columns {
    () => {
        "v.id AS version_id, v.document_id AS version_document_id, \
         (SELECT p.id FROM document_versions p WHERE p.project_id = v.project_id \
             AND p.document_id = v.document_id AND p.ordinal = v.ordinal - 1) AS version_previous, \
         v.path AS version_path, v.authors AS version_authors, v.run AS version_run, \
         v.cause AS version_cause, v.at AS version_at, v.content AS version_content, \
         v.size AS version_size, v.was_straightened AS version_was_straightened"
    };
}

mod conflicts;
mod live;
mod texts;
mod versions;

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{DocumentRows, StoreResult};
use yw_app::records::{DocumentFilter, DocumentsWithPaths, ListedDocument};
use yw_domain::document::{Document, DocumentKind, DocumentPath, FormerPath, NameKey};
use yw_domain::ids::{DocumentId, MemberId, ProjectId, VersionId};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, opt_nanos};
use crate::error::corrupt;

/// The columns of a document, under the names that [`document`] reads.
macro_rules! document_columns {
    () => {
        "d.id, d.path, d.head, d.removed_at"
    };
}

fn document(row: &SqliteRow) -> StoreResult<Document> {
    let f = Fields::of(row, "documents");
    Ok(Document {
        id: DocumentId(f.number("id")?),
        path: f.parse("path", DocumentPath::parse)?,
        head: VersionId(f.number("head")?),
        removed_at: f.opt_time("removed_at")?,
    })
}

fn former_path(row: &SqliteRow) -> StoreResult<FormerPath> {
    let f = Fields::of(row, "document_paths");
    Ok(FormerPath {
        document: DocumentId(f.number("document_id")?),
        path: f.parse("path", DocumentPath::parse)?,
        moved_by: MemberId(f.number("moved_by")?),
        through: VersionId(f.number("through")?),
        is_rewriting: f.flag("is_rewriting")?,
    })
}

const fn kind_name(kind: DocumentKind) -> &'static str {
    match kind {
        DocumentKind::Note => "note",
        DocumentKind::File => "file",
    }
}

#[async_trait]
impl DocumentRows for SqliteTx {
    async fn insert_document(
        &mut self,
        project: ProjectId,
        document: &Document,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO documents (project_id, id, path, path_key, name_key, kind, head, removed_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(int(project.get())?)
        .bind(int(document.id.get())?)
        .bind(document.path.as_str())
        .bind(document.path.key().as_str().to_owned())
        .bind(document.path.name_key().as_str().to_owned())
        .bind(kind_name(document.path.kind()))
        .bind(int(document.head.get())?)
        .bind(opt_nanos(document.removed_at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn update_document(
        &mut self,
        project: ProjectId,
        document: &Document,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE documents SET path = ?3, path_key = ?4, name_key = ?5, kind = ?6, head = ?7, \
             removed_at = ?8 WHERE project_id = ?1 AND id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(document.id.get())?)
        .bind(document.path.as_str())
        .bind(document.path.key().as_str().to_owned())
        .bind(document.path.name_key().as_str().to_owned())
        .bind(kind_name(document.path.kind()))
        .bind(int(document.head.get())?)
        .bind(opt_nanos(document.removed_at)?);
        match self.run(statement).await? {
            0 => Err(corrupt("documents: the document to change is not stored")),
            _ => Ok(()),
        }
    }

    async fn document(
        &mut self,
        project: ProjectId,
        id: DocumentId,
    ) -> StoreResult<Option<Document>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            document_columns!(),
            " FROM documents d WHERE d.project_id = ?1 AND d.id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        let row = self.optional(statement).await?;
        row.as_ref().map(document).transpose()
    }

    async fn documents_named(
        &mut self,
        project: ProjectId,
        names: &BTreeSet<NameKey>,
    ) -> StoreResult<DocumentsWithPaths> {
        let names: Vec<&str> = names.iter().map(NameKey::as_str).collect();
        let (project, names) = (int(project.get())?, json(&names)?);
        let statement = sqlx::query(concat!(
            "SELECT ",
            document_columns!(),
            " FROM documents d WHERE d.project_id = ?1 AND d.id IN (\
                 SELECT id FROM documents \
                 WHERE project_id = ?1 AND name_key IN (SELECT value FROM json_each(?2)) \
                 UNION SELECT document_id FROM document_paths \
                 WHERE project_id = ?1 AND name_key IN (SELECT value FROM json_each(?2))) \
             ORDER BY d.id"
        ));
        let rows = self.all(statement.bind(project).bind(names)).await?;
        let documents: Vec<Document> = rows.iter().map(document).collect::<StoreResult<_>>()?;
        let ids = documents
            .iter()
            .map(|document| int(document.id.get()))
            .collect::<StoreResult<Vec<i64>>>()?;
        let statement = sqlx::query(
            "SELECT document_id, path, moved_by, through, is_rewriting FROM document_paths \
             WHERE project_id = ?1 AND document_id IN (SELECT value FROM json_each(?2)) \
             ORDER BY document_id, path_key",
        );
        let rows = self.all(statement.bind(project).bind(json(&ids)?)).await?;
        let former = rows.iter().map(former_path).collect::<StoreResult<_>>()?;
        Ok(DocumentsWithPaths { documents, former })
    }

    async fn documents(
        &mut self,
        project: ProjectId,
        filter: &DocumentFilter,
        after: Option<DocumentId>,
        most: u32,
    ) -> StoreResult<Vec<ListedDocument>> {
        // Every path in a folder is between the folder with a slash and the folder with the character after it.
        let folder = filter.folder.as_ref();
        let bounds = folder.map(|folder| {
            let key = folder.key();
            (format!("{}/", key.as_str()), format!("{}0", key.as_str()))
        });
        let (from, to) = bounds.unzip();
        let statement = sqlx::query(concat!(
            "SELECT ",
            document_columns!(),
            ", ",
            version_columns!(),
            " FROM documents d JOIN document_versions v \
                 ON v.project_id = d.project_id AND v.id = d.head \
             WHERE d.project_id = ?1 AND d.id > ?2 AND (d.removed_at IS NOT NULL) = ?3 \
             AND (?4 IS NULL OR (d.path_key >= ?4 AND d.path_key < ?5)) \
             ORDER BY d.id LIMIT ?6"
        ))
        .bind(int(project.get())?)
        .bind(after.map_or(Ok(-1), |after| int(after.get()))?)
        .bind(filter.removed)
        .bind(from)
        .bind(to)
        .bind(most);
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                Ok(ListedDocument {
                    document: document(row)?,
                    head: versions::version(row)?,
                })
            })
            .collect()
    }

    async fn document_count(&mut self, project: ProjectId) -> StoreResult<u64> {
        let statement = sqlx::query(
            "SELECT COUNT(*) AS count FROM documents WHERE project_id = ?1 AND removed_at IS NULL",
        );
        let row = self.one(statement.bind(int(project.get())?)).await?;
        Fields::of(&row, "documents").number("count")
    }

    async fn notes_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
        most: u32,
    ) -> StoreResult<Vec<Document>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            document_columns!(),
            " FROM documents d WHERE d.project_id = ?1 AND d.kind = 'note' AND d.head > ?2 \
             AND d.removed_at IS NULL ORDER BY d.head LIMIT ?3"
        ))
        .bind(int(project.get())?)
        .bind(int(version.get())?)
        .bind(most);
        self.all(statement).await?.iter().map(document).collect()
    }

    async fn documents_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
        most: u32,
    ) -> StoreResult<Vec<Document>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            document_columns!(),
            " FROM documents d WHERE d.project_id = ?1 AND d.head > ?2 ORDER BY d.head LIMIT ?3"
        ))
        .bind(int(project.get())?)
        .bind(int(version.get())?)
        .bind(most);
        self.all(statement).await?.iter().map(document).collect()
    }

    async fn note_count_after(
        &mut self,
        project: ProjectId,
        version: VersionId,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "SELECT COUNT(*) AS count FROM documents \
             WHERE project_id = ?1 AND kind = 'note' AND head > ?2 AND removed_at IS NULL",
        )
        .bind(int(project.get())?)
        .bind(int(version.get())?);
        let row = self.one(statement).await?;
        Fields::of(&row, "documents").number("count")
    }

    async fn note_count_beyond(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        version: VersionId,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "SELECT COUNT(*) AS count FROM documents \
             WHERE project_id = ?1 AND kind = 'note' AND (id > ?2 OR head > ?3) AND removed_at IS NULL",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?)
        .bind(int(version.get())?);
        let row = self.one(statement).await?;
        Fields::of(&row, "documents").number("count")
    }

    async fn put_former_path(&mut self, project: ProjectId, path: &FormerPath) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO document_paths \
             (project_id, document_id, path_key, path, name_key, moved_by, through, is_rewriting) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
             ON CONFLICT (project_id, document_id, path_key) DO UPDATE SET path = ?4, \
             moved_by = ?6, through = ?7, is_rewriting = ?8",
        )
        .bind(int(project.get())?)
        .bind(int(path.document.get())?)
        .bind(path.path.key().as_str().to_owned())
        .bind(path.path.as_str())
        .bind(path.path.name_key().as_str().to_owned())
        .bind(int(path.moved_by.get())?)
        .bind(int(path.through.get())?)
        .bind(path.is_rewriting);
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_former_path(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM document_paths \
             WHERE project_id = ?1 AND document_id = ?2 AND path_key = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(document.get())?)
        .bind(path.key().as_str().to_owned());
        self.run(statement).await?;
        Ok(())
    }

    async fn rewriting_paths(&mut self, project: ProjectId) -> StoreResult<Vec<FormerPath>> {
        let statement = sqlx::query(
            "SELECT document_id, path, moved_by, through, is_rewriting FROM document_paths \
             WHERE project_id = ?1 AND is_rewriting = 1 ORDER BY through, document_id, path_key",
        );
        let rows = self.all(statement.bind(int(project.get())?)).await?;
        rows.iter().map(former_path).collect()
    }

    async fn rewriting_projects(&mut self) -> StoreResult<Vec<ProjectId>> {
        let statement = sqlx::query(concat!(
            "SELECT DISTINCT project_id FROM document_paths \
             WHERE is_rewriting = 1 AND project_id NOT IN ",
            closed_projects!(),
            " ORDER BY project_id"
        ));
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                Ok(ProjectId(
                    Fields::of(row, "document_paths").number("project_id")?,
                ))
            })
            .collect()
    }

    async fn put_link_left(
        &mut self,
        project: ProjectId,
        within: DocumentId,
        leads_to: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO document_links_left (project_id, document_id, leads_to, path_key) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
        )
        .bind(int(project.get())?)
        .bind(int(within.get())?)
        .bind(int(leads_to.get())?)
        .bind(path.key().as_str().to_owned());
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_links_left(
        &mut self,
        project: ProjectId,
        within: DocumentId,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM document_links_left WHERE project_id = ?1 AND document_id = ?2",
        );
        let (project, within) = (int(project.get())?, int(within.get())?);
        self.run(statement.bind(project).bind(within)).await?;
        Ok(())
    }

    async fn links_left(
        &mut self,
        project: ProjectId,
        leads_to: DocumentId,
        path: &DocumentPath,
    ) -> StoreResult<Vec<DocumentId>> {
        let statement = sqlx::query(
            "SELECT document_id FROM document_links_left \
             WHERE project_id = ?1 AND leads_to = ?2 AND path_key = ?3 ORDER BY document_id",
        )
        .bind(int(project.get())?)
        .bind(int(leads_to.get())?)
        .bind(path.key().as_str().to_owned());
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                Ok(DocumentId(
                    Fields::of(row, "document_links_left").number("document_id")?,
                ))
            })
            .collect()
    }
}
