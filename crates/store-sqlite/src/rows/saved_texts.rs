//! The texts members saved for themselves.

use async_trait::async_trait;

use yw_app::ports::{SavedTextRows, StoreResult};
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::saved_text::{SavedText, SavedWords, TextName};

use crate::SqliteTx;
use crate::codec::{Fields, int};

const TEXTS: &str = "saved_texts";

#[async_trait]
impl SavedTextRows for SqliteTx {
    async fn saved_texts(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<SavedText>> {
        let statement = sqlx::query(
            "SELECT name, words FROM saved_texts WHERE project_id = ?1 AND member_id = ?2 \
             ORDER BY name",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                let f = Fields::of(row, TEXTS);
                Ok(SavedText {
                    name: f.parse("name", TextName::parse)?,
                    words: f.parse("words", SavedWords::parse)?,
                })
            })
            .collect()
    }

    async fn save_text(
        &mut self,
        project: ProjectId,
        member: MemberId,
        text: &SavedText,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO saved_texts (project_id, member_id, name, words) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (project_id, member_id, name) DO UPDATE SET words = excluded.words",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(text.name.as_str())
        .bind(text.words.as_str());
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_saved_text(
        &mut self,
        project: ProjectId,
        member: MemberId,
        name: &TextName,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM saved_texts WHERE project_id = ?1 AND member_id = ?2 AND name = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(name.as_str());
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_saved_texts_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        let statement =
            sqlx::query("DELETE FROM saved_texts WHERE project_id = ?1 AND member_id = ?2")
                .bind(int(project.get())?)
                .bind(int(member.get())?);
        self.run(statement).await?;
        Ok(())
    }
}
