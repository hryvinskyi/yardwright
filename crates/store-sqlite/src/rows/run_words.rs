//! What members said to managed runs.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{RunWordRows, StoreResult};
use yw_domain::ids::ProjectId;
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::run::words::{KeptWords, RunWords, SaidToRun, WordPictures, WordsStand};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos, opt_nanos};

const WORDS: &str = "run_words";

/// The words of a row, which tells nothing of their pictures.
fn bare_words(row: &SqliteRow) -> StoreResult<KeptWords> {
    let f = Fields::of(row, WORDS);
    let stand = match (f.opt_time("heard_at")?, f.opt_time("taken_at")?) {
        (Some(heard), _) => WordsStand::Heard(heard),
        (None, Some(asked)) => WordsStand::Asked(asked),
        (None, None) => WordsStand::Waiting,
    };
    Ok(KeptWords {
        said: SaidToRun {
            key: f.parse("key", SendingKey::parse)?,
            text: f.parse("text", RunWords::parse)?,
            pictures: WordPictures::default(),
            wish: f.opt_json("wish")?,
        },
        said_at: f.time("said_at")?,
        stand,
        too_old_came_at: f.opt_time("too_old_at")?,
    })
}

#[async_trait]
impl RunWordRows for SqliteTx {
    async fn run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<KeptWords>> {
        let statement = sqlx::query(
            "SELECT key, text, said_at, taken_at, heard_at, too_old_at, wish FROM run_words \
             WHERE project_id = ?1 AND run = ?2",
        )
        .bind(int(project.get())?)
        .bind(run.as_str());
        let row = self.optional(statement).await?;
        let Some(mut words) = row.as_ref().map(bare_words).transpose()? else {
            return Ok(None);
        };
        let pictures = self.pictures_of_words(project, run, &words.said.key);
        words.said.pictures = pictures.await?;
        Ok(Some(words))
    }

    async fn save_run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &KeptWords,
    ) -> StoreResult<()> {
        let (taken_at, heard_at) = match words.stand {
            WordsStand::Waiting => (None, None),
            WordsStand::Asked(at) => (Some(at), None),
            WordsStand::Heard(at) => (None, Some(at)),
        };
        let statement = sqlx::query(
            "INSERT INTO run_words \
             (project_id, run, key, text, said_at, taken_at, heard_at, too_old_at, wish) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
             ON CONFLICT (project_id, run) DO UPDATE SET key = excluded.key, \
             text = excluded.text, said_at = excluded.said_at, taken_at = excluded.taken_at, \
             heard_at = excluded.heard_at, too_old_at = excluded.too_old_at, \
             wish = excluded.wish",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(words.said.key.as_str())
        .bind(words.said.text.as_str())
        .bind(nanos(words.said_at)?)
        .bind(opt_nanos(taken_at)?)
        .bind(opt_nanos(heard_at)?)
        .bind(opt_nanos(words.too_old_came_at)?)
        .bind(words.said.wish.as_ref().map(json).transpose()?);
        self.run(statement).await?;
        self.name_pictures(project, run, &words.said).await
    }

    async fn delete_run_words(&mut self, project: ProjectId, run: &RunKey) -> StoreResult<()> {
        for gone in [
            "DELETE FROM run_word_pictures WHERE project_id = ?1 AND run = ?2 \
             AND words = (SELECT key FROM run_words WHERE project_id = ?1 AND run = ?2)",
            "DELETE FROM run_words WHERE project_id = ?1 AND run = ?2",
        ] {
            let gone = sqlx::query(gone)
                .bind(int(project.get())?)
                .bind(run.as_str());
            self.run(gone).await?;
        }
        Ok(())
    }
}
