//! What members said to managed runs.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{RunWordRows, StoreResult};
use yw_domain::ids::ProjectId;
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::run::words::{KeptWords, RunWords, SaidToRun, WordsStand};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos, opt_nanos};

const WORDS: &str = "run_words";

fn kept_words(row: &SqliteRow) -> StoreResult<KeptWords> {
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
        },
        said_at: f.time("said_at")?,
        stand,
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
            "SELECT key, text, said_at, taken_at, heard_at FROM run_words \
             WHERE project_id = ?1 AND run = ?2",
        )
        .bind(int(project.get())?)
        .bind(run.as_str());
        self.all(statement)
            .await?
            .first()
            .map(kept_words)
            .transpose()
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
            "INSERT INTO run_words (project_id, run, key, text, said_at, taken_at, heard_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT (project_id, run) DO UPDATE SET key = excluded.key, \
             text = excluded.text, said_at = excluded.said_at, taken_at = excluded.taken_at, \
             heard_at = excluded.heard_at",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(words.said.key.as_str())
        .bind(words.said.text.as_str())
        .bind(nanos(words.said_at)?)
        .bind(opt_nanos(taken_at)?)
        .bind(opt_nanos(heard_at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_run_words(&mut self, project: ProjectId, run: &RunKey) -> StoreResult<()> {
        let statement = sqlx::query("DELETE FROM run_words WHERE project_id = ?1 AND run = ?2")
            .bind(int(project.get())?)
            .bind(run.as_str());
        self.run(statement).await?;
        Ok(())
    }
}
