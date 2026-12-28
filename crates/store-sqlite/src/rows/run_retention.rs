//! What is deleted of the runs: what they did, once it is past its date, and what their member alone may
//! read, once that member leaves.

use yw_app::ports::StoreResult;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::retention::StepsPast;

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos};

/// Deletes what up to `most` runs past their date did, changed and were told, and what their pictures
/// hold; how many runs lost anything.
pub(super) async fn delete_past(
    tx: &mut SqliteTx,
    project: ProjectId,
    past: &StepsPast,
    most: u32,
) -> StoreResult<u64> {
    let statement = sqlx::query(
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
                         AND (runs.ended_at IS NOT NULL OR w.said_at < ?3))) \
         ORDER BY run LIMIT ?4",
    )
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
        let words = sqlx::query(
            "DELETE FROM run_words WHERE project_id = ?1 AND run = ?2 AND (said_at < ?3 \
             OR EXISTS (SELECT 1 FROM runs r WHERE r.project_id = ?1 AND r.run = ?2 \
                        AND r.ended_at IS NOT NULL))",
        )
        .bind(int(project.get())?)
        .bind(run)
        .bind(nanos(past.silent)?);
        tx.run(words).await?;
    }
    Ok(u64::try_from(runs.len()).unwrap_or(u64::MAX))
}

/// Deletes what `member` alone may read of their runs.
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
        "DELETE FROM run_changes WHERE project_id = ?1 AND run IN \
         (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2)",
        "DELETE FROM run_pictures WHERE project_id = ?1 AND run IN \
         (SELECT run FROM runs WHERE project_id = ?1 AND member_id = ?2 \
          AND json_extract(story, '$.shared') IS NOT 1)",
        "UPDATE runs SET story = NULL WHERE project_id = ?1 AND member_id = ?2 \
         AND json_extract(story, '$.shared') IS NOT 1",
    ] {
        let gone = sqlx::query(gone)
            .bind(int(project.get())?)
            .bind(int(member.get())?);
        tx.run(gone).await?;
    }
    Ok(())
}
