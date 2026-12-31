//! The evidence given on work items.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{EvidenceRows, StoreError, StoreResult};
use yw_app::records::GivenEvidence;
use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::item::{Evidence, EvidenceDigest};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos};

fn given(row: &SqliteRow) -> StoreResult<GivenEvidence> {
    let f = Fields::of(row, "item_evidence");
    Ok(GivenEvidence {
        item: ItemId(f.number("item_id")?),
        by: MemberId(f.number("author")?),
        at: f.time("at")?,
        text: f.parse("text", Evidence::parse)?,
        digest: f.parse("hash", EvidenceDigest::parse)?,
    })
}

#[async_trait]
impl EvidenceRows for SqliteTx {
    async fn insert_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()> {
        self.run(
            sqlx::query(
                "INSERT INTO item_evidence (project_id, item_id, author, at, text, hash) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .bind(int(project.get())?)
            .bind(int(evidence.item.get())?)
            .bind(int(evidence.by.get())?)
            .bind(nanos(evidence.at)?)
            .bind(evidence.text.as_str().to_owned())
            .bind(evidence.digest.as_str().to_owned()),
        )
        .await?;
        Ok(())
    }

    async fn attest_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()> {
        let changed = self
            .run(
                sqlx::query(
                    "UPDATE item_evidence SET author = ?4, at = ?5 \
                 WHERE project_id = ?1 AND item_id = ?2 AND hash = ?3",
                )
                .bind(int(project.get())?)
                .bind(int(evidence.item.get())?)
                .bind(evidence.digest.as_str().to_owned())
                .bind(int(evidence.by.get())?)
                .bind(nanos(evidence.at)?),
            )
            .await?;
        if changed != 1 {
            return Err(StoreError::Corrupt {
                what: "the evidence being attested is missing".to_owned(),
            });
        }
        Ok(())
    }

    async fn evidence_given(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenEvidence>> {
        let statement = sqlx::query(
            "SELECT item_id, author, at, text, hash FROM item_evidence \
             WHERE project_id = ?1 AND item_id = ?2 ORDER BY at, rowid",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.all(statement).await?.iter().map(given).collect()
    }
}
