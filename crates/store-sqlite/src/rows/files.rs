//! The files attached to items and to the notes on them, and what they hold.

use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{FileRows, StoreResult};
use yw_domain::ids::{FileId, ItemId, MemberId, NoteId, ProjectId};
use yw_domain::item::{AttachedFile, FileKind, FileName, FilePlace, SendingKey};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos};
use crate::error::corrupt;

fn attached(row: &SqliteRow) -> StoreResult<AttachedFile> {
    let f = Fields::of(row, "item_files");
    let place = match (f.text("place")?.as_str(), f.opt_number("note_id")?) {
        ("item", None) => FilePlace::Item,
        ("draft", None) => FilePlace::Draft,
        ("note", Some(note)) => FilePlace::Note(NoteId(note)),
        _ => return Err(f.bad("place", "no place a file has")),
    };
    Ok(AttachedFile {
        id: FileId(f.number("id")?),
        item: ItemId(f.number("item_id")?),
        place,
        name: f.parse("name", FileName::parse)?,
        kind: f.parse("kind", FileKind::parse)?,
        size: f.number("size")?,
        by: MemberId(f.number("author")?),
        at: f.time("at")?,
    })
}

/// The read of a project's (`?1`) files, without the condition that says which.
macro_rules! files_where {
    ($condition:literal) => {
        concat!(
            "SELECT id, item_id, place, note_id, name, kind, size, author, at FROM item_files \
             WHERE project_id = ?1 AND ",
            $condition
        )
    };
}

impl SqliteTx {
    /// Deletes the files on a note, with their content.
    pub(super) async fn delete_files_on(&mut self, project: i64, note: i64) -> StoreResult<()> {
        let contents = sqlx::query(
            "DELETE FROM file_contents WHERE project_id = ?1 AND file_id IN \
                 (SELECT id FROM item_files WHERE project_id = ?1 AND note_id = ?2)",
        );
        self.run(contents.bind(project).bind(note)).await?;
        let files = sqlx::query("DELETE FROM item_files WHERE project_id = ?1 AND note_id = ?2");
        self.run(files.bind(project).bind(note)).await?;
        Ok(())
    }
}

#[async_trait]
impl FileRows for SqliteTx {
    async fn insert_file(
        &mut self,
        project: ProjectId,
        file: &AttachedFile,
        key: &SendingKey,
        content: Vec<u8>,
    ) -> StoreResult<()> {
        let (place, note) = match file.place {
            FilePlace::Item => ("item", None),
            FilePlace::Draft => ("draft", None),
            FilePlace::Note(note) => ("note", Some(int(note.get())?)),
        };
        let (project, id) = (int(project.get())?, int(file.id.get())?);
        let row = sqlx::query(
            "INSERT INTO item_files (project_id, id, item_id, place, note_id, name, kind, size, \
             author, at, upload_key) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .bind(project)
        .bind(id)
        .bind(int(file.item.get())?)
        .bind(place)
        .bind(note)
        .bind(file.name.as_str().to_owned())
        .bind(file.kind.as_str())
        .bind(int(file.size)?)
        .bind(int(file.by.get())?)
        .bind(nanos(file.at)?)
        .bind(key.as_str().to_owned());
        self.run(row).await?;
        let held = sqlx::query(
            "INSERT INTO file_contents (project_id, file_id, content) VALUES (?1, ?2, ?3)",
        );
        self.run(held.bind(project).bind(id).bind(content)).await?;
        Ok(())
    }

    async fn file(&mut self, project: ProjectId, id: FileId) -> StoreResult<Option<AttachedFile>> {
        let statement = sqlx::query(files_where!("id = ?2"))
            .bind(int(project.get())?)
            .bind(int(id.get())?);
        let row = self.optional(statement).await?;
        row.as_ref().map(attached).transpose()
    }

    async fn file_by_key(
        &mut self,
        project: ProjectId,
        author: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<AttachedFile>> {
        let statement = sqlx::query(files_where!("author = ?2 AND upload_key = ?3"))
            .bind(int(project.get())?)
            .bind(int(author.get())?)
            .bind(key.as_str().to_owned());
        let row = self.optional(statement).await?;
        row.as_ref().map(attached).transpose()
    }

    async fn file_content(
        &mut self,
        project: ProjectId,
        id: FileId,
    ) -> StoreResult<Option<Vec<u8>>> {
        let statement =
            sqlx::query("SELECT content FROM file_contents WHERE project_id = ?1 AND file_id = ?2")
                .bind(int(project.get())?)
                .bind(int(id.get())?);
        let row = self.optional(statement).await?;
        row.map(|row| {
            row.try_get("content")
                .map_err(|error| corrupt(format!("file_contents.content: {error}")))
        })
        .transpose()
    }

    async fn files_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<AttachedFile>> {
        let statement = sqlx::query(files_where!(
            "item_id = ?2 AND place <> 'draft' ORDER BY at, id"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.all(statement).await?.iter().map(attached).collect()
    }

    async fn drafts_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
        author: MemberId,
    ) -> StoreResult<Vec<AttachedFile>> {
        let statement = sqlx::query(files_where!(
            "item_id = ?2 AND author = ?3 AND place = 'draft' ORDER BY at, id"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(int(author.get())?);
        self.all(statement).await?.iter().map(attached).collect()
    }

    async fn files_size(&mut self, project: ProjectId) -> StoreResult<u64> {
        let statement = sqlx::query(
            "SELECT (SELECT COALESCE(SUM(size), 0) FROM item_files WHERE project_id = ?1) \
             + (SELECT COALESCE(SUM(size), 0) FROM run_pictures \
                WHERE project_id = ?1 AND missing IS NULL) \
             + (SELECT COALESCE(SUM(size), 0) FROM run_word_pictures \
                WHERE project_id = ?1) \
             + (SELECT COALESCE(SUM(size), 0) FROM document_files \
                WHERE project_id = ?1) AS size",
        )
        .bind(int(project.get())?);
        let row = self.optional(statement).await?;
        row.map_or(Ok(0), |row| Fields::of(&row, "item_files").number("size"))
    }

    async fn put_on_note(
        &mut self,
        project: ProjectId,
        id: FileId,
        note: NoteId,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE item_files SET place = 'note', note_id = ?3 \
             WHERE project_id = ?1 AND id = ?2 AND place = 'draft'",
        )
        .bind(int(project.get())?)
        .bind(int(id.get())?)
        .bind(int(note.get())?);
        if self.run(statement).await? == 1 {
            Ok(())
        } else {
            Err(corrupt("the draft to put on a note could not be found"))
        }
    }

    async fn delete_file(&mut self, project: ProjectId, id: FileId) -> StoreResult<bool> {
        let (project, id) = (int(project.get())?, int(id.get())?);
        let content =
            sqlx::query("DELETE FROM file_contents WHERE project_id = ?1 AND file_id = ?2");
        self.run(content.bind(project).bind(id)).await?;
        let file = sqlx::query("DELETE FROM item_files WHERE project_id = ?1 AND id = ?2");
        Ok(self.run(file.bind(project).bind(id)).await? == 1)
    }

    async fn delete_old_drafts(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
        most: u32,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(files_where!(
            "place = 'draft' AND at < ?2 ORDER BY at, id LIMIT ?3"
        ))
        .bind(int(project.get())?)
        .bind(nanos(before)?)
        .bind(i64::from(most));
        let old: Vec<AttachedFile> = self
            .all(statement)
            .await?
            .iter()
            .map(attached)
            .collect::<StoreResult<_>>()?;
        for draft in &old {
            self.delete_file(project, draft.id).await?;
        }
        Ok(old.len() as u64)
    }
}
