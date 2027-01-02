//! The checks of what the documents say about the code, and the addresses in them that led somewhere.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{StatementRows, StoreResult};
use yw_app::records::{CheckFilter, CheckSending};
use yw_domain::commit::CommitSha;
use yw_domain::document::ContentDigest;
use yw_domain::ids::{CheckId, DocumentId, MemberId, ProjectId, VersionId};
use yw_domain::item::SendingKey;
use yw_domain::repo::RepoId;
use yw_domain::run::RunKey;
use yw_domain::statement::{
    AddressText, CheckWords, InForce, KeptCheck, KnownAddress, ParagraphDigest, StatementCheck,
};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos};
use crate::error::corrupt;

/// The columns of a check, as [`kept`] reads them.
macro_rules! check_columns {
    () => {
        "id, document_id, paragraph, version_id, member_id, run, at, said, addresses, left_out, \
         forced_at, forced_in"
    };
}

fn kept(row: &SqliteRow) -> StoreResult<KeptCheck> {
    let f = Fields::of(row, "statement_checks");
    let in_force = match (f.opt_time("forced_at")?, f.opt_json("forced_in")?) {
        (Some(at), Some(commits)) => Some(InForce { commits, at }),
        (None, None) => None,
        (Some(_), None) | (None, Some(_)) => {
            return Err(f.bad("forced_at", "only half of since when it is in force"));
        }
    };
    let check = StatementCheck {
        id: CheckId(f.number("id")?),
        document: DocumentId(f.number("document_id")?),
        paragraph: f.parse("paragraph", ParagraphDigest::parse)?,
        version: VersionId(f.number("version_id")?),
        by: MemberId(f.number("member_id")?),
        run: f.opt_parse("run", RunKey::parse)?,
        at: f.time("at")?,
        said: f.opt_parse("said", CheckWords::parse)?,
        addresses: f.json("addresses")?,
        left_out: f.json("left_out")?,
    };
    Ok(KeptCheck { check, in_force })
}

fn known(document: DocumentId, row: &SqliteRow) -> StoreResult<KnownAddress> {
    let f = Fields::of(row, "statement_addresses");
    Ok(KnownAddress {
        document,
        written: f.parse("written", AddressText::parse)?,
        repo: f.parse("repo", RepoId::parse)?,
        path: f.text("path")?,
        symbol: f.opt_text("symbol")?,
        commit: f.parse("commit", CommitSha::parse)?,
    })
}

#[async_trait]
impl StatementRows for SqliteTx {
    async fn insert_check(
        &mut self,
        project: ProjectId,
        check: &StatementCheck,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO statement_checks \
             (project_id, id, document_id, paragraph, version_id, member_id, run, at, said, addresses, left_out) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .bind(int(project.get())?)
        .bind(int(check.id.get())?)
        .bind(int(check.document.get())?)
        .bind(check.paragraph.as_str())
        .bind(int(check.version.get())?)
        .bind(int(check.by.get())?)
        .bind(check.run.as_ref().map(RunKey::as_str))
        .bind(nanos(check.at)?)
        .bind(check.said.as_ref().map(CheckWords::as_str))
        .bind(json(&check.addresses)?)
        .bind(json(&check.left_out)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn put_in_force(
        &mut self,
        project: ProjectId,
        check: CheckId,
        since: &InForce,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE statement_checks SET forced_in = CASE WHEN forced_at IS NULL THEN ?3 ELSE forced_in END, \
             forced_at = coalesce(forced_at, ?4) WHERE project_id = ?1 AND id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(check.get())?)
        .bind(json(&since.commits)?)
        .bind(nanos(since.at)?);
        match self.run(statement).await? {
            0 => Err(corrupt(
                "statement_checks: the check to put in force is not stored",
            )),
            _ => Ok(()),
        }
    }

    async fn check(&mut self, project: ProjectId, id: CheckId) -> StoreResult<Option<KeptCheck>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            check_columns!(),
            " FROM statement_checks WHERE project_id = ?1 AND id = ?2"
        ));
        let statement = statement.bind(int(project.get())?).bind(int(id.get())?);
        let row = self.optional(statement).await?;
        row.as_ref().map(kept).transpose()
    }

    async fn checks(
        &mut self,
        project: ProjectId,
        filter: CheckFilter<'_>,
        before: Option<CheckId>,
        most: u32,
    ) -> StoreResult<Vec<KeptCheck>> {
        let statement = match filter.document {
            Some(document) => sqlx::query(concat!(
                "SELECT ",
                check_columns!(),
                " FROM statement_checks WHERE project_id = ?1 AND id < ?2 \
                 AND (?3 IS NULL OR paragraph IN (SELECT value FROM json_each(?3))) \
                 AND document_id = ?5 ORDER BY id DESC LIMIT ?4"
            ))
            .bind(int(project.get())?)
            .bind(before_id(before)?)
            .bind(filter.paragraphs.map(json).transpose()?)
            .bind(i64::from(most))
            .bind(int(document.get())?),
            None => sqlx::query(concat!(
                "SELECT ",
                check_columns!(),
                " FROM statement_checks WHERE project_id = ?1 AND id < ?2 \
                 AND (?3 IS NULL OR paragraph IN (SELECT value FROM json_each(?3))) \
                 ORDER BY id DESC LIMIT ?4"
            ))
            .bind(int(project.get())?)
            .bind(before_id(before)?)
            .bind(filter.paragraphs.map(json).transpose()?)
            .bind(i64::from(most)),
        };
        self.all(statement).await?.iter().map(kept).collect()
    }

    async fn checks_waiting(
        &mut self,
        project: ProjectId,
        after: Option<CheckId>,
        most: u32,
    ) -> StoreResult<Vec<StatementCheck>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            check_columns!(),
            " FROM statement_checks WHERE project_id = ?1 AND forced_at IS NULL AND id > ?2 \
             ORDER BY id LIMIT ?3"
        ))
        .bind(int(project.get())?)
        .bind(after.map_or(Ok(-1), |after| int(after.get()))?)
        .bind(i64::from(most));
        let rows = self.all(statement).await?;
        rows.iter().map(|row| Ok(kept(row)?.check)).collect()
    }

    async fn insert_check_sending(
        &mut self,
        project: ProjectId,
        sending: &CheckSending,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO statement_sendings (project_id, member_id, key, asked, check_id) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(int(project.get())?)
        .bind(int(sending.by.get())?)
        .bind(sending.key.as_str())
        .bind(sending.asked.as_str())
        .bind(int(sending.check.get())?);
        self.run(statement).await?;
        Ok(())
    }

    async fn check_sending(
        &mut self,
        project: ProjectId,
        by: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<CheckSending>> {
        let statement = sqlx::query(
            "SELECT asked, check_id FROM statement_sendings \
             WHERE project_id = ?1 AND member_id = ?2 AND key = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(by.get())?)
        .bind(key.as_str());
        let row = self.optional(statement).await?;
        row.map(|row| {
            let f = Fields::of(&row, "statement_sendings");
            Ok(CheckSending {
                by,
                key: key.clone(),
                asked: f.parse("asked", ContentDigest::parse)?,
                check: CheckId(f.number("check_id")?),
            })
        })
        .transpose()
    }

    async fn keep_known_addresses(
        &mut self,
        project: ProjectId,
        addresses: &[KnownAddress],
    ) -> StoreResult<()> {
        for address in addresses {
            let statement = sqlx::query(
                "INSERT INTO statement_addresses \
                 (project_id, document_id, repo, written, path, symbol, \"commit\") \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING",
            )
            .bind(int(project.get())?)
            .bind(int(address.document.get())?)
            .bind(address.repo.as_str())
            .bind(address.written.as_str())
            .bind(address.path.as_str())
            .bind(address.symbol.as_deref())
            .bind(address.commit.as_str());
            self.run(statement).await?;
        }
        Ok(())
    }

    async fn known_addresses(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Vec<KnownAddress>> {
        let statement = sqlx::query(
            "SELECT repo, written, path, symbol, \"commit\" FROM statement_addresses \
             WHERE project_id = ?1 AND document_id = ?2 ORDER BY repo, written",
        );
        let statement = statement.bind(int(project.get())?);
        let rows = self.all(statement.bind(int(document.get())?)).await?;
        rows.iter().map(|row| known(document, row)).collect()
    }

    async fn drop_known_addresses(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        except: &BTreeSet<AddressText>,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM statement_addresses WHERE project_id = ?1 AND document_id = ?2 \
             AND written NOT IN (SELECT value FROM json_each(?3))",
        );
        let statement = statement.bind(int(project.get())?);
        let statement = statement.bind(int(document.get())?).bind(json(except)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn erase_checks(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        versions: &BTreeSet<VersionId>,
        except: &BTreeSet<ParagraphDigest>,
    ) -> StoreResult<()> {
        let project = int(project.get())?;
        let statement = sqlx::query(
            "DELETE FROM statement_checks WHERE project_id = ?1 AND document_id = ?2 \
             AND version_id IN (SELECT value FROM json_each(?3)) \
             AND paragraph NOT IN (SELECT value FROM json_each(?4)) RETURNING id",
        )
        .bind(project)
        .bind(int(document.get())?)
        .bind(json(versions)?)
        .bind(json(except)?);
        let rows = self.all(statement).await?;
        let gone = rows
            .iter()
            .map(|row| Fields::of(row, "statement_checks").int("id"));
        let gone = gone.collect::<StoreResult<Vec<i64>>>()?;
        let sendings = sqlx::query(
            "DELETE FROM statement_sendings WHERE project_id = ?1 \
             AND check_id IN (SELECT value FROM json_each(?2))",
        );
        self.run(sendings.bind(project).bind(json(&gone)?)).await?;
        Ok(())
    }
}

/// The id before which a page begins; that of no check when it begins at the latest one.
fn before_id(before: Option<CheckId>) -> StoreResult<i64> {
    before.map_or(Ok(i64::MAX), |before| int(before.get()))
}
