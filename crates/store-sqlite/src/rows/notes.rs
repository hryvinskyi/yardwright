//! The notes written on items, and the reactions given to them.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{NoteRows, StoreError, StoreResult};
use yw_app::records::{GivenReaction, SourceKey, StoredNote};
use yw_domain::ids::{ItemId, MemberId, NoteId, ProjectId};
use yw_domain::item::{Note, NoteText, Reaction};
use yw_domain::member::ExternalLogin;

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos, opt_nanos};

fn stored(row: &SqliteRow) -> StoreResult<StoredNote> {
    let f = Fields::of(row, "item_notes");
    Ok(StoredNote {
        note: Note {
            id: NoteId(f.number("id")?),
            item: ItemId(f.number("item_id")?),
            text: f.parse("text", NoteText::parse)?,
            by: MemberId(f.number("author")?),
            at: f.time("at")?,
            edited_at: f.opt_time("edited_at")?,
            publish: f.flag("published")?,
            tracker_author: f.opt_parse("tracker_author", ExternalLogin::parse)?,
        },
        source_key: f.opt_parse("source_key", SourceKey::parse)?,
    })
}

fn given(row: &SqliteRow) -> StoreResult<GivenReaction> {
    let f = Fields::of(row, "note_reactions");
    Ok(GivenReaction {
        note: NoteId(f.number("note_id")?),
        by: MemberId(f.number("member_id")?),
        reaction: f.parse("reaction", Reaction::parse)?,
        at: f.time("at")?,
    })
}

/// The read of a project's (`?1`) notes, without the condition that says which.
macro_rules! notes_where {
    ($condition:literal) => {
        concat!(
            "SELECT id, item_id, author, at, edited_at, text, published, source_key, \
             tracker_author FROM item_notes WHERE project_id = ?1 AND ",
            $condition
        )
    };
}

impl SqliteTx {
    /// Runs a statement that is to change the one note it names.
    async fn change_one_note(
        &mut self,
        statement: super::Statement<'_>,
        missing: &str,
    ) -> StoreResult<()> {
        if self.run(statement).await? == 1 {
            Ok(())
        } else {
            Err(StoreError::Corrupt {
                what: missing.to_owned(),
            })
        }
    }
}

#[async_trait]
impl NoteRows for SqliteTx {
    async fn insert_note(
        &mut self,
        project: ProjectId,
        note: &Note,
        key: Option<&SourceKey>,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query(
                "INSERT INTO item_notes (project_id, id, item_id, author, at, text, published, \
                 source_key, tracker_author) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )
            .bind(int(project.get())?)
            .bind(int(note.id.get())?)
            .bind(int(note.item.get())?)
            .bind(int(note.by.get())?)
            .bind(nanos(note.at)?)
            .bind(note.text.as_str().to_owned())
            .bind(i64::from(note.publish))
            .bind(key.map(|key| key.as_str().to_owned()))
            .bind(
                note.tracker_author
                    .as_ref()
                    .map(|login| login.as_str().to_owned()),
            ),
        )
        .await?;
        Ok(())
    }

    async fn note(&mut self, project: ProjectId, id: NoteId) -> StoreResult<Option<StoredNote>> {
        let statement = sqlx::query(notes_where!("id = ?2"))
            .bind(int(project.get())?)
            .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(stored)
            .transpose()
    }

    async fn save_note(&mut self, project: ProjectId, note: &Note) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE item_notes SET text = ?3, edited_at = ?4 WHERE project_id = ?1 AND id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(note.id.get())?)
        .bind(note.text.as_str().to_owned())
        .bind(opt_nanos(note.edited_at)?);
        self.change_one_note(statement, "the note to change could not be found")
            .await
    }

    async fn delete_note(&mut self, project: ProjectId, id: NoteId) -> StoreResult<()> {
        let (project, id) = (int(project.get())?, int(id.get())?);
        let reactions =
            sqlx::query("DELETE FROM note_reactions WHERE project_id = ?1 AND note_id = ?2")
                .bind(project)
                .bind(id);
        self.run(reactions).await?;
        self.delete_files_on(project, id).await?;
        let note = sqlx::query("DELETE FROM item_notes WHERE project_id = ?1 AND id = ?2")
            .bind(project)
            .bind(id);
        self.change_one_note(note, "the note to delete could not be found")
            .await
    }

    async fn note_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<Note>> {
        let statement = sqlx::query(notes_where!("source_key = ?2"))
            .bind(int(project.get())?)
            .bind(key.as_str().to_owned());
        let row = self.optional(statement).await?;
        Ok(row
            .as_ref()
            .map(stored)
            .transpose()?
            .map(|found| found.note))
    }

    async fn private_notes_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<StoredNote>> {
        let statement = sqlx::query(notes_where!(
            "item_id = ?2 AND author = ?3 AND published = 0 AND tracker_author IS NULL ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(stored).collect()
    }

    async fn bind_note_source_key(
        &mut self,
        project: ProjectId,
        note: NoteId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE item_notes SET source_key = ?3 \
             WHERE project_id = ?1 AND id = ?2 AND source_key IS NULL",
        )
        .bind(int(project.get())?)
        .bind(int(note.get())?)
        .bind(key.as_str().to_owned());
        self.change_one_note(statement, "the unkeyed note could not be found")
            .await
    }

    async fn notes_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<StoredNote>> {
        let statement = sqlx::query(notes_where!("item_id = ?2 ORDER BY at DESC, id DESC"))
            .bind(int(project.get())?)
            .bind(int(item.get())?);
        self.all(statement).await?.iter().map(stored).collect()
    }

    async fn react(&mut self, project: ProjectId, given: &GivenReaction) -> StoreResult<bool> {
        let statement = sqlx::query(
            "INSERT INTO note_reactions (project_id, note_id, member_id, reaction, at) \
             VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING",
        )
        .bind(int(project.get())?)
        .bind(int(given.note.get())?)
        .bind(int(given.by.get())?)
        .bind(given.reaction.as_str())
        .bind(nanos(given.at)?);
        Ok(self.run(statement).await? == 1)
    }

    async fn take_reaction_back(
        &mut self,
        project: ProjectId,
        given: &GivenReaction,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "DELETE FROM note_reactions \
             WHERE project_id = ?1 AND note_id = ?2 AND member_id = ?3 AND reaction = ?4",
        )
        .bind(int(project.get())?)
        .bind(int(given.note.get())?)
        .bind(int(given.by.get())?)
        .bind(given.reaction.as_str());
        Ok(self.run(statement).await? == 1)
    }

    async fn reactions_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenReaction>> {
        let statement = sqlx::query(
            "SELECT note_id, member_id, reaction, at FROM note_reactions \
             WHERE project_id = ?1 AND note_id IN \
                 (SELECT id FROM item_notes WHERE project_id = ?1 AND item_id = ?2) \
             ORDER BY at, rowid",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.all(statement).await?.iter().map(given).collect()
    }
}
