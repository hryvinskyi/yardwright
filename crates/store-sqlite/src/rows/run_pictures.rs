//! The pictures the stories of managed runs name.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use sqlx::Row;
use time::OffsetDateTime;

use yw_app::ports::{PictureStand, PictureStands, RunPictureRows, StoreResult};
use yw_domain::ids::ProjectId;
use yw_domain::run::RunKey;
use yw_domain::run::view::{Picture, PictureDigest};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos};

const PICTURES: &str = "run_pictures";
/// Why a picture is not kept, as the table names it.
const NO_ROOM: &str = "no_room";
const OLD: &str = "old";

fn stand(f: &Fields<'_>) -> StoreResult<PictureStand> {
    match f.opt_text("missing")?.as_deref() {
        None => Ok(PictureStand::Kept),
        Some(NO_ROOM) => Ok(PictureStand::NoRoom),
        Some(OLD) => Ok(PictureStand::Old),
        Some(other) => Err(f.bad("missing", other)),
    }
}

#[async_trait]
impl RunPictureRows for SqliteTx {
    async fn run_pictures(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, PictureStands>> {
        let runs: Vec<&str> = runs.iter().map(RunKey::as_str).collect();
        let statement = sqlx::query(
            "SELECT run, sha256, missing FROM run_pictures \
             WHERE project_id = ?1 AND run IN (SELECT value FROM json_each(?2))",
        )
        .bind(int(project.get())?)
        .bind(json(&runs)?);
        let mut found: BTreeMap<RunKey, PictureStands> = BTreeMap::new();
        for row in &self.all(statement).await? {
            let f = Fields::of(row, PICTURES);
            let of_run = found.entry(f.parse("run", RunKey::parse)?).or_default();
            of_run.insert(f.parse("sha256", PictureDigest::parse)?, stand(&f)?);
        }
        Ok(found)
    }

    async fn run_picture_content(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        sha256: &PictureDigest,
    ) -> StoreResult<Option<Vec<u8>>> {
        let statement = sqlx::query(
            "SELECT content FROM run_pictures \
             WHERE project_id = ?1 AND run = ?2 AND sha256 = ?3 AND content IS NOT NULL",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(sha256.as_str());
        let row = self.optional(statement).await?;
        row.map(|row| {
            row.try_get("content")
                .map_err(|error| Fields::of(&row, PICTURES).bad("content", error))
        })
        .transpose()
    }

    async fn save_run_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        picture: &Picture,
        content: Option<Vec<u8>>,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        let size = picture.size();
        let missing = content.is_none().then_some(NO_ROOM);
        let statement = sqlx::query(
            "INSERT INTO run_pictures \
             (project_id, run, sha256, size, width, height, at, missing, content) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
             ON CONFLICT (project_id, run, sha256) DO UPDATE SET size = excluded.size, \
             width = excluded.width, height = excluded.height, at = excluded.at, \
             missing = excluded.missing, content = excluded.content",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(picture.sha256().as_str())
        .bind(int(picture.bytes())?)
        .bind(i64::from(size.width))
        .bind(i64::from(size.height))
        .bind(nanos(at)?)
        .bind(missing)
        .bind(content);
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_run_pictures(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        gone: &BTreeSet<PictureDigest>,
    ) -> StoreResult<()> {
        let gone: Vec<&str> = gone.iter().map(PictureDigest::as_str).collect();
        let statement = sqlx::query(
            "DELETE FROM run_pictures WHERE project_id = ?1 AND run = ?2 \
             AND sha256 IN (SELECT value FROM json_each(?3))",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(json(&gone)?);
        self.run(statement).await?;
        Ok(())
    }
}
