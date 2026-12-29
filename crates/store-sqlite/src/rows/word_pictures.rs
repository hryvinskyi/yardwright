//! The pictures members add to what they say to managed runs.

use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{KeptWordPicture, StoreResult, WordPictureRows};
use yw_domain::ids::ProjectId;
use yw_domain::item::{FileKind, FileName, SendingKey};
use yw_domain::run::RunKey;
use yw_domain::run::words::{SaidToRun, WordPicture, WordPictures};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos};
use crate::error::{corrupt, unstorable};

const PICTURES: &str = "run_word_pictures";

fn picture(row: &SqliteRow) -> StoreResult<WordPicture> {
    let f = Fields::of(row, PICTURES);
    Ok(WordPicture {
        key: f.parse("key", SendingKey::parse)?,
        name: f.parse("name", FileName::parse)?,
        kind: f.parse("kind", FileKind::parse)?,
        size: f.number("size")?,
    })
}

impl SqliteTx {
    /// The pictures of a run that the words under the key `words` name.
    pub(super) async fn pictures_of_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &SendingKey,
    ) -> StoreResult<WordPictures> {
        let statement = sqlx::query(
            "SELECT key, name, kind, size FROM run_word_pictures \
             WHERE project_id = ?1 AND run = ?2 AND words = ?3 ORDER BY place",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(words.as_str());
        let rows = self.all(statement).await?;
        let pictures = rows.iter().map(picture).collect::<StoreResult<_>>()?;
        WordPictures::new(pictures).map_err(|error| corrupt(format!("{PICTURES}.words: {error}")))
    }

    /// Has the words said to a run name their pictures.
    pub(super) async fn name_pictures(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        said: &SaidToRun,
    ) -> StoreResult<()> {
        for (place, picture) in (0_i64..).zip(said.pictures.all()) {
            let statement = sqlx::query(
                "UPDATE run_word_pictures SET words = ?4, place = ?5 \
                 WHERE project_id = ?1 AND run = ?2 AND key = ?3",
            )
            .bind(int(project.get())?)
            .bind(run.as_str())
            .bind(picture.key.as_str())
            .bind(said.key.as_str())
            .bind(place);
            if self.run(statement).await? != 1 {
                return Err(corrupt("a picture that words name could not be found"));
            }
        }
        Ok(())
    }
}

#[async_trait]
impl WordPictureRows for SqliteTx {
    async fn insert_word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        picture: &WordPicture,
        at: OffsetDateTime,
        content: Vec<u8>,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO run_word_pictures (project_id, run, key, name, kind, size, at, content) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(picture.key.as_str())
        .bind(picture.name.as_str())
        .bind(picture.kind.as_str())
        .bind(int(picture.size)?)
        .bind(nanos(at)?)
        .bind(content);
        self.run(statement).await?;
        Ok(())
    }

    async fn word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<Option<KeptWordPicture>> {
        let statement = sqlx::query(
            "SELECT key, name, kind, size, words, at FROM run_word_pictures \
             WHERE project_id = ?1 AND run = ?2 AND key = ?3",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(key.as_str());
        let row = self.optional(statement).await?;
        row.map(|row| {
            let f = Fields::of(&row, PICTURES);
            Ok(KeptWordPicture {
                picture: picture(&row)?,
                words: f.opt_parse("words", SendingKey::parse)?,
                added_at: f.time("at")?,
            })
        })
        .transpose()
    }

    async fn word_picture_content(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<Option<Vec<u8>>> {
        let statement = sqlx::query(
            "SELECT content FROM run_word_pictures \
             WHERE project_id = ?1 AND run = ?2 AND key = ?3",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(key.as_str());
        let row = self.optional(statement).await?;
        row.map(|row| {
            row.try_get("content")
                .map_err(|error| Fields::of(&row, PICTURES).bad("content", error))
        })
        .transpose()
    }

    async fn count_word_pictures(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<usize> {
        let statement = sqlx::query(
            "SELECT COUNT(*) AS pictures FROM run_word_pictures WHERE project_id = ?1 AND run = ?2",
        )
        .bind(int(project.get())?)
        .bind(run.as_str());
        let row = self.optional(statement).await?;
        let count = row.map_or(Ok(0), |row| Fields::of(&row, PICTURES).number("pictures"))?;
        usize::try_from(count).map_err(|_| unstorable("a number of pictures"))
    }

    async fn delete_word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "DELETE FROM run_word_pictures \
             WHERE project_id = ?1 AND run = ?2 AND key = ?3 AND words IS NULL",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(key.as_str());
        Ok(self.run(statement).await? == 1)
    }

    async fn delete_pictures_of_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &SendingKey,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM run_word_pictures WHERE project_id = ?1 AND run = ?2 AND words = ?3",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(words.as_str());
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_old_word_pictures(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
        most: u32,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "DELETE FROM run_word_pictures WHERE project_id = ?1 AND (run, key) IN \
             (SELECT run, key FROM run_word_pictures \
              WHERE project_id = ?1 AND words IS NULL AND at < ?2 ORDER BY at, run, key LIMIT ?3)",
        )
        .bind(int(project.get())?)
        .bind(nanos(before)?)
        .bind(i64::from(most));
        self.run(statement).await
    }
}
