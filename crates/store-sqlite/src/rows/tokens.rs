//! API tokens.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{StoreResult, TokenRows};
use yw_app::records::{InProject, TokenRecord};
use yw_app::token::{TokenHash, TokenPrefix};
use yw_domain::ids::{MemberId, ProjectId};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos, opt_nanos};

/// The columns of a token, as [`token`] reads them.
macro_rules! token_cols {
    () => {
        "hash, prefix, member_id, created_at, revoked_at, again_key"
    };
}

fn token(row: &SqliteRow) -> StoreResult<TokenRecord> {
    let f = Fields::of(row, "tokens");
    Ok(TokenRecord {
        hash: TokenHash::new(f.text("hash")?),
        prefix: f.parse("prefix", TokenPrefix::from_stored)?,
        member: MemberId(f.number("member_id")?),
        created_at: f.time("created_at")?,
        revoked_at: f.opt_time("revoked_at")?,
        again_key: f.opt_text("again_key")?.map(TokenHash::new),
    })
}

fn in_project(row: &SqliteRow) -> StoreResult<InProject<TokenRecord>> {
    Ok(InProject {
        project: ProjectId(Fields::of(row, "tokens").number("project_id")?),
        record: token(row)?,
    })
}

#[async_trait]
impl TokenRows for SqliteTx {
    async fn insert_token(&mut self, project: ProjectId, record: &TokenRecord) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tokens (project_id, hash, prefix, member_id, created_at, revoked_at, \
             again_key) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(int(project.get())?)
        .bind(record.hash.as_str().to_owned())
        .bind(record.prefix.as_str().to_owned())
        .bind(int(record.member.get())?)
        .bind(nanos(record.created_at)?)
        .bind(opt_nanos(record.revoked_at)?)
        .bind(record.again_key.as_ref().map(|key| key.as_str().to_owned()));
        self.run(statement).await?;
        Ok(())
    }

    async fn token_by_hash(
        &mut self,
        hash: &TokenHash,
    ) -> StoreResult<Option<InProject<TokenRecord>>> {
        let statement = sqlx::query(concat!(
            "SELECT project_id, ",
            token_cols!(),
            " FROM tokens WHERE hash = ?1"
        ))
        .bind(hash.as_str().to_owned());
        let row = self.optional(statement).await?;
        row.as_ref().map(in_project).transpose()
    }

    async fn token_by_again_key(
        &mut self,
        key: &TokenHash,
    ) -> StoreResult<Option<InProject<TokenRecord>>> {
        let statement = sqlx::query(concat!(
            "SELECT project_id, ",
            token_cols!(),
            " FROM tokens WHERE again_key = ?1"
        ))
        .bind(key.as_str().to_owned());
        let row = self.optional(statement).await?;
        row.as_ref().map(in_project).transpose()
    }

    async fn token_by_prefix(
        &mut self,
        project: ProjectId,
        prefix: &TokenPrefix,
    ) -> StoreResult<Option<TokenRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            token_cols!(),
            " FROM tokens WHERE project_id = ?1 AND prefix = ?2"
        ))
        .bind(int(project.get())?)
        .bind(prefix.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(token)
            .transpose()
    }

    async fn tokens_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<TokenRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            token_cols!(),
            " FROM tokens WHERE project_id = ?1 AND member_id = ?2 ORDER BY created_at, hash"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(token).collect()
    }

    async fn revoke_token(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE tokens SET revoked_at = COALESCE(revoked_at, ?3) \
             WHERE project_id = ?1 AND hash = ?2",
        )
        .bind(int(project.get())?)
        .bind(hash.as_str().to_owned())
        .bind(nanos(at)?);
        self.run(statement).await?;
        Ok(())
    }
}
