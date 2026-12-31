//! Members' outside channels.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{ChannelRows, StoreResult};
use yw_app::records::{ChannelRecord, ChannelState, InProject};
use yw_app::token::TokenHash;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::notify::{ChannelAddress, ChannelKind, MailAddress};

use crate::SqliteTx;
use crate::codec::{Fields, int, name, nanos};

/// The columns of `notify_channels c` a channel is read from by [`channel`].
macro_rules! channel_cols {
    () => {
        "c.member_id, c.kind, c.state, c.address, c.code_hash, c.expires_at, c.tries_used, c.at, \
         c.reason, c.created_at, c.signs_in"
    };
}

/// A channel's state as the columns that hold it.
struct ChannelColumns<'a> {
    state: &'static str,
    address: Option<&'a str>,
    code: Option<&'a str>,
    expires_at: Option<i64>,
    tries_used: Option<i64>,
    at: Option<i64>,
    reason: Option<&'a str>,
    signs_in: bool,
}

fn channel_columns(state: &ChannelState) -> StoreResult<ChannelColumns<'_>> {
    Ok(match state {
        ChannelState::Pending {
            address,
            code,
            expires_at,
            tries_used,
        } => ChannelColumns {
            state: "pending",
            address: address.as_ref().map(ChannelAddress::as_str),
            code: Some(code.as_str()),
            expires_at: Some(nanos(*expires_at)?),
            tries_used: Some(i64::from(*tries_used)),
            at: None,
            reason: None,
            signs_in: false,
        },
        ChannelState::Confirmed {
            address,
            at,
            signs_in,
        } => ChannelColumns {
            state: "confirmed",
            address: Some(address.as_str()),
            code: None,
            expires_at: None,
            tries_used: None,
            at: Some(nanos(*at)?),
            reason: None,
            signs_in: *signs_in,
        },
        ChannelState::Broken {
            address,
            at,
            reason,
        } => ChannelColumns {
            state: "broken",
            address: Some(address.as_str()),
            code: None,
            expires_at: None,
            tries_used: None,
            at: Some(nanos(*at)?),
            reason: Some(reason.as_str()),
            signs_in: false,
        },
    })
}

fn channel(row: &SqliteRow) -> StoreResult<ChannelRecord> {
    let f = Fields::of(row, "notify_channels");
    let kind: ChannelKind = f.named("kind")?;
    let address = |text: &str| ChannelAddress::parse(kind, text);
    let state = match f.text("state")?.as_str() {
        "pending" => ChannelState::Pending {
            address: f.opt_parse("address", address)?,
            code: TokenHash::new(f.text("code_hash")?),
            expires_at: f.time("expires_at")?,
            tries_used: f.count("tries_used")?,
        },
        "confirmed" => ChannelState::Confirmed {
            address: f.parse("address", address)?,
            at: f.time("at")?,
            signs_in: f.flag("signs_in")?,
        },
        "broken" => ChannelState::Broken {
            address: f.parse("address", address)?,
            at: f.time("at")?,
            reason: f.text("reason")?,
        },
        _ => return Err(f.bad("state", "not a state of a channel")),
    };
    Ok(ChannelRecord {
        member: MemberId(f.number("member_id")?),
        kind,
        state,
        created_at: f.time("created_at")?,
    })
}

/// A channel whose row names its project too.
fn channel_in_project(row: &SqliteRow) -> StoreResult<InProject<ChannelRecord>> {
    Ok(InProject {
        project: ProjectId(Fields::of(row, "notify_channels").number("project_id")?),
        record: channel(row)?,
    })
}

#[async_trait]
impl ChannelRows for SqliteTx {
    async fn notify_projects(&mut self) -> StoreResult<Vec<ProjectId>> {
        let statement = sqlx::query(concat!(
            "SELECT DISTINCT project_id FROM notify_channels \
             WHERE state = 'confirmed' AND project_id NOT IN ",
            closed_projects!(),
            " ORDER BY project_id"
        ));
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                Fields::of(row, "notify_channels")
                    .number("project_id")
                    .map(ProjectId)
            })
            .collect()
    }

    async fn put_channel(&mut self, project: ProjectId, record: &ChannelRecord) -> StoreResult<()> {
        let columns = channel_columns(&record.state)?;
        let statement = sqlx::query(
            "INSERT INTO notify_channels (project_id, member_id, kind, state, address, code_hash, \
             expires_at, tries_used, at, reason, created_at, signs_in) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) \
             ON CONFLICT (project_id, member_id, kind) DO UPDATE SET state = excluded.state, \
             address = excluded.address, code_hash = excluded.code_hash, \
             expires_at = excluded.expires_at, tries_used = excluded.tries_used, \
             at = excluded.at, reason = excluded.reason, created_at = excluded.created_at, \
             signs_in = excluded.signs_in",
        )
        .bind(int(project.get())?)
        .bind(int(record.member.get())?)
        .bind(name(&record.kind)?)
        .bind(columns.state)
        .bind(columns.address)
        .bind(columns.code)
        .bind(columns.expires_at)
        .bind(columns.tries_used)
        .bind(columns.at)
        .bind(columns.reason)
        .bind(nanos(record.created_at)?)
        .bind(columns.signs_in);
        self.run(statement).await?;
        Ok(())
    }

    async fn channels_signing_in(
        &mut self,
        mailbox: &MailAddress,
    ) -> StoreResult<Vec<InProject<ChannelRecord>>> {
        let statement = sqlx::query(concat!(
            "SELECT c.project_id, ",
            channel_cols!(),
            " FROM notify_channels c \
             WHERE c.signs_in = 1 AND c.address = ?1 COLLATE NOCASE \
             AND c.project_id NOT IN (SELECT id FROM projects WHERE moved_at IS NOT NULL) \
             ORDER BY c.project_id, c.member_id"
        ))
        .bind(mailbox.as_str().to_owned());
        self.all(statement)
            .await?
            .iter()
            .map(channel_in_project)
            .collect()
    }

    async fn channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<ChannelRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            channel_cols!(),
            " FROM notify_channels c WHERE c.project_id = ?1 AND c.member_id = ?2 ORDER BY c.kind"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(channel).collect()
    }

    async fn delete_channel(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "DELETE FROM notify_channels WHERE project_id = ?1 AND member_id = ?2 AND kind = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(name(&kind)?);
        Ok(self.run(statement).await? > 0)
    }

    async fn delete_channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<u64> {
        let clock =
            sqlx::query("DELETE FROM notify_code_clock WHERE project_id = ?1 AND member_id = ?2")
                .bind(int(project.get())?)
                .bind(int(member.get())?);
        self.run(clock).await?;
        let statement =
            sqlx::query("DELETE FROM notify_channels WHERE project_id = ?1 AND member_id = ?2")
                .bind(int(project.get())?)
                .bind(int(member.get())?);
        self.run(statement).await
    }

    async fn code_drawn_at(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<Option<OffsetDateTime>> {
        let statement = sqlx::query(
            "SELECT drawn_at FROM notify_code_clock \
             WHERE project_id = ?1 AND member_id = ?2 AND kind = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(name(&kind)?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Fields::of(row, "notify_code_clock").time("drawn_at"))
            .transpose()
    }

    async fn record_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO notify_code_clock (project_id, member_id, kind, drawn_at) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (project_id, member_id, kind) DO UPDATE SET drawn_at = excluded.drawn_at",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(name(&kind)?)
        .bind(nanos(at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn forget_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "DELETE FROM notify_code_clock WHERE project_id = ?1 AND member_id = ?2 AND kind = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(name(&kind)?);
        Ok(self.run(statement).await? > 0)
    }

    async fn members_confirmed_since(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, OffsetDateTime)>> {
        let statement = sqlx::query(
            "SELECT member_id, MIN(at) AS since FROM notify_channels \
             WHERE project_id = ?1 AND state = 'confirmed' GROUP BY member_id ORDER BY member_id",
        )
        .bind(int(project.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "notify_channels");
                Ok((MemberId(f.number("member_id")?), f.time("since")?))
            })
            .collect()
    }

    async fn pending_link_by_code_any_project(
        &mut self,
        code: &TokenHash,
    ) -> StoreResult<Option<InProject<ChannelRecord>>> {
        let statement = sqlx::query(concat!(
            "SELECT c.project_id, ",
            channel_cols!(),
            " FROM notify_channels c \
             WHERE c.state = 'pending' AND c.kind = 'telegram' AND c.code_hash = ?1 \
             AND c.project_id NOT IN ",
            closed_projects!()
        ))
        .bind(code.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(channel_in_project)
            .transpose()
    }

    async fn unexpired_link_pending_any_project(
        &mut self,
        now: OffsetDateTime,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(concat!(
            "SELECT EXISTS (SELECT 1 FROM notify_channels \
             WHERE state = 'pending' AND kind = 'telegram' AND expires_at > ?1 \
             AND project_id NOT IN ",
            closed_projects!(),
            ") AS waiting"
        ))
        .bind(nanos(now)?);
        let row = self.one(statement).await?;
        Fields::of(&row, "notify_channels").flag("waiting")
    }

    async fn delete_expired_pending_channels(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "DELETE FROM notify_channels \
             WHERE project_id = ?1 AND state = 'pending' AND expires_at <= ?2",
        )
        .bind(int(project.get())?)
        .bind(nanos(now)?);
        self.run(statement).await
    }
}
