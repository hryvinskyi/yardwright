//! Invitations into a project.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{InvitationRows, StoreResult};
use yw_app::records::InProject;
use yw_app::token::TokenHash;
use yw_domain::ids::{InvitationId, MemberId, ProjectId};
use yw_domain::invitation::{Invitation, InvitationEnd, Mailed};
use yw_domain::notify::MailAddress;

use crate::SqliteTx;
use crate::codec::{Fields, int, name, nanos, opt_nanos};

/// The columns of an invitation, as [`invitation`] reads them.
macro_rules! invitation_cols {
    () => {
        "id, role, made_by, made_at, expires_at, mailed_at, mailed_to, ended_at, used_by"
    };
}

fn invitation(row: &SqliteRow) -> StoreResult<Invitation> {
    let f = Fields::of(row, "invitations");
    let to = f.opt_parse("mailed_to", MailAddress::parse)?;
    let used_by = f.opt_number("used_by")?.map(MemberId);
    Ok(Invitation {
        id: InvitationId(f.number("id")?),
        role: f.named("role")?,
        by: f.opt_number("made_by")?.map(MemberId),
        made_at: f.time("made_at")?,
        expires_at: f.time("expires_at")?,
        mailed: f.opt_time("mailed_at")?.map(|at| Mailed { at, to }),
        end: f.opt_time("ended_at")?.map(|at| match used_by {
            Some(member) => InvitationEnd::Used { at, member },
            None => InvitationEnd::Withdrawn { at },
        }),
    })
}

/// What `ended_at` and `used_by` hold for this end.
fn end_columns(end: &InvitationEnd) -> StoreResult<(i64, Option<i64>)> {
    match end {
        InvitationEnd::Used { at, member } => Ok((nanos(*at)?, Some(int(member.get())?))),
        InvitationEnd::Withdrawn { at } => Ok((nanos(*at)?, None)),
    }
}

#[async_trait]
impl InvitationRows for SqliteTx {
    async fn insert_invitation(
        &mut self,
        project: ProjectId,
        invitation: &Invitation,
        secret: &TokenHash,
    ) -> StoreResult<()> {
        let (ended_at, used_by) = invitation
            .end
            .as_ref()
            .map(end_columns)
            .transpose()?
            .unzip();
        let mailed = invitation.mailed.as_ref();
        let to = mailed.and_then(|mailed| mailed.to.as_ref());
        let statement = sqlx::query(concat!(
            "INSERT INTO invitations (project_id, secret_hash, ",
            invitation_cols!(),
            ") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ))
        .bind(int(project.get())?)
        .bind(secret.as_str().to_owned())
        .bind(int(invitation.id.get())?)
        .bind(name(&invitation.role)?)
        .bind(invitation.by.map(|by| int(by.get())).transpose()?)
        .bind(nanos(invitation.made_at)?)
        .bind(nanos(invitation.expires_at)?)
        .bind(opt_nanos(mailed.map(|mailed| mailed.at))?)
        .bind(to.map(|to| to.as_str().to_owned()))
        .bind(ended_at)
        .bind(used_by.flatten());
        self.run(statement).await?;
        Ok(())
    }

    async fn invitation_by_secret(
        &mut self,
        secret: &TokenHash,
    ) -> StoreResult<Option<InProject<Invitation>>> {
        let statement = sqlx::query(concat!(
            "SELECT project_id, ",
            invitation_cols!(),
            " FROM invitations WHERE secret_hash = ?1"
        ))
        .bind(secret.as_str().to_owned());
        let Some(row) = self.optional(statement).await? else {
            return Ok(None);
        };
        Ok(Some(InProject {
            project: ProjectId(Fields::of(&row, "invitations").number("project_id")?),
            record: invitation(&row)?,
        }))
    }

    async fn invitation(
        &mut self,
        project: ProjectId,
        id: InvitationId,
    ) -> StoreResult<Option<Invitation>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            invitation_cols!(),
            " FROM invitations WHERE project_id = ?1 AND id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(invitation)
            .transpose()
    }

    async fn invitations(&mut self, project: ProjectId) -> StoreResult<Vec<Invitation>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            invitation_cols!(),
            " FROM invitations WHERE project_id = ?1 ORDER BY made_at DESC, id DESC"
        ))
        .bind(int(project.get())?);
        self.all(statement).await?.iter().map(invitation).collect()
    }

    async fn end_invitation(
        &mut self,
        project: ProjectId,
        id: InvitationId,
        end: &InvitationEnd,
    ) -> StoreResult<()> {
        let (ended_at, used_by) = end_columns(end)?;
        let statement = sqlx::query(
            "UPDATE invitations SET ended_at = ?3, used_by = ?4, mailed_to = NULL \
             WHERE project_id = ?1 AND id = ?2 AND ended_at IS NULL",
        )
        .bind(int(project.get())?)
        .bind(int(id.get())?)
        .bind(ended_at)
        .bind(used_by);
        self.run(statement).await?;
        Ok(())
    }

    async fn withdraw_invitations_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "UPDATE invitations SET ended_at = ?3, mailed_to = NULL \
             WHERE project_id = ?1 AND made_by = ?2 AND ended_at IS NULL AND expires_at > ?3",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(nanos(at)?);
        self.run(statement).await
    }

    async fn open_invitations(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<usize> {
        let statement = sqlx::query(
            "SELECT count(*) AS n FROM invitations \
             WHERE project_id = ?1 AND ended_at IS NULL AND expires_at > ?2",
        )
        .bind(int(project.get())?)
        .bind(nanos(now)?);
        counted(&self.one(statement).await?)
    }

    async fn mailed_invitations_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<usize> {
        let statement = sqlx::query(
            "SELECT count(*) AS n FROM invitations WHERE project_id = ?1 AND mailed_at >= ?2",
        )
        .bind(int(project.get())?)
        .bind(nanos(since)?);
        counted(&self.one(statement).await?)
    }

    async fn clear_old_invitations(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<u64> {
        let of = int(project.get())?;
        let expired = sqlx::query(
            "UPDATE invitations SET mailed_to = NULL \
             WHERE project_id = ?1 AND mailed_to IS NOT NULL AND expires_at <= ?2",
        )
        .bind(of)
        .bind(nanos(now)?);
        self.run(expired).await?;
        let old = sqlx::query(
            "DELETE FROM invitations \
             WHERE project_id = ?1 AND coalesce(ended_at, expires_at) <= ?2",
        )
        .bind(of)
        .bind(nanos(now - Invitation::KEPT)?);
        self.run(old).await
    }
}

/// The count a query answers as `n`.
fn counted(row: &SqliteRow) -> StoreResult<usize> {
    let f = Fields::of(row, "invitations");
    usize::try_from(f.number("n")?).map_err(|_| f.bad("n", "more than can be counted"))
}
