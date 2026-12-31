//! What is deleted of the runs: what they did, once it is past its date, and what their member alone may
//! read, once that member leaves.

use yw_app::ports::StoreResult;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::retention::StepsPast;

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos};

/// Whether a picture `p` for the agent of the run `runs`, which is past its date, goes with its steps.
/// While nobody reported the run over, two kinds stay: those of words said since the silence began
/// (`?3`), as these words do, and those added since then that no words name yet. The runs are chosen and
/// their pictures deleted by this one condition: a run chosen for a picture that then stayed would be
/// chosen again without end.
macro_rules! past_picture {
    () => {
        "(runs.ended_at IS NOT NULL \
          OR (p.words IS NULL AND p.at < ?3) \
          OR (p.words IS NOT NULL AND NOT EXISTS \
              (SELECT 1 FROM run_words w WHERE w.project_id = p.project_id AND w.run = p.run \
               AND w.key = p.words AND w.said_at >= ?3)))"
    };
}

/// Deletes what up to `most` runs past their date did, changed and were told, and what their pictures
/// hold; how many runs lost anything.
pub(super) async fn delete_past(
    tx: &mut SqliteTx,
    project: ProjectId,
    past: &StepsPast,
    most: u32,
) -> StoreResult<u64> {
    let statement = sqlx::query(concat!(
        "SELECT run FROM runs WHERE project_id = ?1 \
         AND (ended_at < ?2 OR (ended_at IS NULL AND reported_at < ?3)) \
         AND (EXISTS (SELECT 1 FROM run_steps s \
                      WHERE s.project_id = runs.project_id AND s.run = runs.run) \
              OR EXISTS (SELECT 1 FROM run_changes c \
                         WHERE c.project_id = runs.project_id AND c.run = runs.run) \
              OR EXISTS (SELECT 1 FROM run_pictures p \
                         WHERE p.project_id = runs.project_id AND p.run = runs.run \
                         AND p.missing IS NULL) \
              OR EXISTS (SELECT 1 FROM run_words w \
                         WHERE w.project_id = runs.project_id AND w.run = runs.run \
                         AND (runs.ended_at IS NOT NULL OR w.said_at < ?3)) \
              OR EXISTS (SELECT 1 FROM run_word_pictures p \
                         WHERE p.project_id = runs.project_id AND p.run = runs.run AND ",
        past_picture!(),
        ")) ORDER BY run LIMIT ?4",
    ))
    .bind(int(project.get())?)
    .bind(nanos(past.ended)?)
    .bind(nanos(past.silent)?)
    .bind(i64::from(most));
    let runs = tx.all(statement).await?;
    for row in &runs {
        let run = Fields::of(row, "runs").text("run")?;
        for gone in [
            "DELETE FROM run_steps WHERE project_id = ?1 AND run = ?2",
            "DELETE FROM run_changes WHERE project_id = ?1 AND run = ?2",
            "UPDATE run_pictures SET content = NULL, missing = 'old' \
             WHERE project_id = ?1 AND run = ?2 AND missing IS NULL",
        ] {
            let gone = sqlx::query(gone)
                .bind(int(project.get())?)
                .bind(run.clone());
            tx.run(gone).await?;
        }
        for gone in [
            concat!(
                "DELETE FROM run_word_pictures AS p WHERE project_id = ?1 AND run = ?2 \
                 AND EXISTS (SELECT 1 FROM runs WHERE runs.project_id = ?1 AND runs.run = ?2 AND ",
                past_picture!(),
                ")",
            ),
            "DELETE FROM run_words WHERE project_id = ?1 AND run = ?2 AND (said_at < ?3 \
             OR EXISTS (SELECT 1 FROM runs r WHERE r.project_id = ?1 AND r.run = ?2 \
                        AND r.ended_at IS NOT NULL))",
        ] {
            let gone = sqlx::query(gone)
                .bind(int(project.get())?)
                .bind(run.clone())
                .bind(nanos(past.silent)?);
            tx.run(gone).await?;
        }
    }
    Ok(u64::try_from(runs.len()).unwrap_or(u64::MAX))
}

/// Deletes what `member` alone may read of their runs, but for why each stopped, which stays with how it
/// ended.
pub(super) async fn delete_private_of(
    tx: &mut SqliteTx,
    project: ProjectId,
    member: MemberId,
) -> StoreResult<()> {
    for gone in [
        "DELETE FROM run_steps WHERE project_id = ?1 AND run IN \
         (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
        "DELETE FROM run_words WHERE project_id = ?1 AND run IN \
         (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
        "DELETE FROM run_word_pictures WHERE project_id = ?1 AND run IN \
         (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
        "DELETE FROM run_changes WHERE project_id = ?1 AND run IN \
         (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
        "DELETE FROM run_pictures WHERE project_id = ?1 AND run IN \
         (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2 \
          AND json_extract(story, '$.shared') IS NOT 1)",
        "UPDATE runs SET story = NULL WHERE project_id = ?1 AND member_id = ?2 \
         AND json_extract(story, '$.shared') IS NOT 1",
        "UPDATE runs SET spending = NULL, sessions = NULL, began = NULL, drift = NULL \
         WHERE project_id = ?1 AND member_id = ?2",
    ] {
        let gone = sqlx::query(gone)
            .bind(int(project.get())?)
            .bind(int(member.get())?);
        tx.run(gone).await?;
    }
    Ok(())
}
