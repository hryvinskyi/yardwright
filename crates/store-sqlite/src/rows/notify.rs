//! What yw tells members outside their sessions: their channels, the notifications made for
//! them, and the sends of each notification on each channel.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{NotifyRows, StoreResult};
use yw_app::records::{
    BotMessage, ChannelRecord, ChannelState, DueSend, InProject, NotificationRecord,
    NotificationState, RaisedMessage, RunQuestionDelivery, SendGroup, SendRecord, SendState,
    SourceKey,
};
use yw_app::token::TokenHash;
use yw_domain::ids::{BatchId, HoldId, MemberId, NotificationId, ProjectId, ThreadId};
use yw_domain::notify::{ChannelAddress, ChannelKind, MailAddress, NotifySubject};

use super::threads::{message, message_columns, thread_fields};
use crate::SqliteTx;
use crate::codec::{Fields, int, name, nanos};

/// The columns of `notify_channels c` a channel is read from by [`channel`].
macro_rules! channel_cols {
    () => {
        "c.member_id, c.kind, c.state, c.address, c.code_hash, c.expires_at, c.tries_used, c.at, \
         c.reason, c.created_at, c.signs_in"
    };
}

/// The columns of `notifications n` a notification is read from by [`notification`].
macro_rules! notification_cols {
    () => {
        "n.id, n.member_id, n.subject, n.thread_id, n.created_at, n.state, n.settled_at"
    };
}

/// The columns of `notifications n` under the prefix `n_`, for a row that joins a notification to
/// one of its sends.
macro_rules! prefixed_notification_cols {
    () => {
        "n.id AS n_id, n.member_id AS n_member_id, n.subject AS n_subject, \
         n.thread_id AS n_thread_id, n.created_at AS n_created_at, n.state AS n_state, \
         n.settled_at AS n_settled_at"
    };
}

/// The columns of `notification_sends s` a send is read from by [`send`].
macro_rules! send_cols {
    () => {
        "s.notification_id, s.kind, s.state, s.attempts, s.next_attempt_at, s.at, s.batch_id, \
         s.reason"
    };
}

/// The columns of `threads t` under the prefix `t_`, for a row that joins a thread to the record
/// that refers to it.
macro_rules! prefixed_thread_cols {
    () => {
        "t.id AS t_id, t.subject AS t_subject, t.item_id AS t_item_id, \
         t.author_id AS t_author_id, t.to_project AS t_to_project, t.created_at AS t_created_at, \
         (SELECT json_group_array(r.member_id) FROM thread_recipients r \
          WHERE r.project_id = t.project_id AND r.thread_id = t.id) AS t_recipients"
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
            tries_used: count(&f, "tries_used")?,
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

/// A count that fits in 32 bits.
fn count(f: &Fields<'_>, column: &str) -> StoreResult<u32> {
    u32::try_from(f.number(column)?).map_err(|_| f.bad(column, "a count too large"))
}

/// A notification's state as the columns that hold it: its name and when it was settled.
fn notification_columns(state: NotificationState) -> StoreResult<(&'static str, Option<i64>)> {
    Ok(match state {
        NotificationState::Pending => ("pending", None),
        NotificationState::Withdrawn { at } => ("withdrawn", Some(nanos(at)?)),
        NotificationState::Done { at } => ("done", Some(nanos(at)?)),
    })
}

fn notification(row: &SqliteRow) -> StoreResult<NotificationRecord> {
    notification_fields(&Fields::of(row, "notifications"))
}

fn notification_fields(f: &Fields<'_>) -> StoreResult<NotificationRecord> {
    let state = match f.text("state")?.as_str() {
        "pending" => NotificationState::Pending,
        "withdrawn" => NotificationState::Withdrawn {
            at: f.time("settled_at")?,
        },
        "done" => NotificationState::Done {
            at: f.time("settled_at")?,
        },
        _ => return Err(f.bad("state", "not a state of a notification")),
    };
    Ok(NotificationRecord {
        id: NotificationId(f.number("id")?),
        member: MemberId(f.number("member_id")?),
        subject: f.parse("subject", NotifySubject::parse)?,
        thread: ThreadId(f.number("thread_id")?),
        created_at: f.time("created_at")?,
        state,
    })
}

/// A send's state as the columns that hold it: its name, when it was sent or given up, the batch
/// it went out in and why it was given up.
struct SendColumns<'a> {
    state: &'static str,
    at: Option<i64>,
    batch: Option<i64>,
    reason: Option<&'a str>,
}

fn send_columns(state: &SendState) -> StoreResult<SendColumns<'_>> {
    Ok(match state {
        SendState::Pending => SendColumns {
            state: "pending",
            at: None,
            batch: None,
            reason: None,
        },
        SendState::Sent { at, batch } => SendColumns {
            state: "sent",
            at: Some(nanos(*at)?),
            batch: Some(int(batch.get())?),
            reason: None,
        },
        SendState::Failed { at, reason } => SendColumns {
            state: "failed",
            at: Some(nanos(*at)?),
            batch: None,
            reason: Some(reason.as_str()),
        },
    })
}

fn send(row: &SqliteRow) -> StoreResult<SendRecord> {
    let f = Fields::of(row, "notification_sends");
    let state = match f.text("state")?.as_str() {
        "pending" => SendState::Pending,
        "sent" => SendState::Sent {
            at: f.time("at")?,
            batch: BatchId(f.number("batch_id")?),
        },
        "failed" => SendState::Failed {
            at: f.time("at")?,
            reason: f.text("reason")?,
        },
        _ => return Err(f.bad("state", "not a state of a send")),
    };
    Ok(SendRecord {
        notification: NotificationId(f.number("notification_id")?),
        kind: f.named("kind")?,
        state,
        attempts: count(&f, "attempts")?,
        next_attempt_at: f.time("next_attempt_at")?,
    })
}

fn raised(row: &SqliteRow) -> StoreResult<RaisedMessage> {
    let f = Fields::of(row, "messages");
    let escalation_arbiters = f
        .opt_parse("arbiters", |text| serde_json::from_str::<Vec<u64>>(text))?
        .map(|members| members.into_iter().map(MemberId).collect::<BTreeSet<_>>());
    Ok(RaisedMessage {
        message: message(row)?,
        thread: thread_fields(&Fields::prefixed(row, "threads", "t_"))?,
        asks_grant: f.flag("asks_grant")?,
        escalation_arbiters,
    })
}

fn due(row: &SqliteRow) -> StoreResult<DueSend> {
    Ok(DueSend {
        send: send(row)?,
        notification: notification_fields(&Fields::prefixed(row, "notifications", "n_"))?,
        thread: thread_fields(&Fields::prefixed(row, "threads", "t_"))?,
    })
}

macro_rules! run_question_columns {
    () => {
        "member_id, hold_id, kind, confirmed_at, attempts, next_try, sent, bot_id, message_id"
    };
}

fn run_question_delivery(row: &SqliteRow) -> StoreResult<RunQuestionDelivery> {
    let f = Fields::of(row, "run_question_deliveries");
    Ok(RunQuestionDelivery {
        member: MemberId(f.number("member_id")?),
        hold: HoldId(f.number("hold_id")?),
        kind: f.named("kind")?,
        confirmed_at: f.time("confirmed_at")?,
        attempts: count(&f, "attempts")?,
        next_try: f.time("next_try")?,
        sent: f.flag("sent")?,
        message: f
            .opt_number("bot_id")?
            .zip(f.opt_number("message_id")?)
            .map(|(bot, id)| BotMessage { bot, id }),
    })
}

#[async_trait]
impl NotifyRows for SqliteTx {
    async fn raised_messages(
        &mut self,
        project: ProjectId,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> StoreResult<Vec<RaisedMessage>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            message_columns!(),
            ", ",
            prefixed_thread_cols!(),
            ", EXISTS (SELECT 1 FROM grant_asks g \
                 WHERE g.project_id = m.project_id AND g.message_id = m.id) AS asks_grant, \
             e.arbiters AS arbiters \
             FROM messages m \
             JOIN threads t ON t.project_id = m.project_id AND t.id = m.thread_id \
             LEFT JOIN escalations e ON e.project_id = m.project_id AND e.message_id = m.id \
             WHERE m.project_id = ?1 AND m.importance IN ('high', 'urgent') \
             AND m.created_at >= ?2 AND m.created_at < ?3 \
             ORDER BY m.created_at, m.id"
        ))
        .bind(int(project.get())?)
        .bind(nanos(from)?)
        .bind(nanos(to)?);
        self.all(statement).await?.iter().map(raised).collect()
    }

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

    async fn run_question_opt_ins(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, ChannelKind)>> {
        let statement = sqlx::query(concat!(
            "SELECT member_id, kind FROM run_question_opt_ins WHERE project_id = ?1
             AND project_id NOT IN ",
            closed_projects!(),
            " ORDER BY member_id, kind"
        ))
        .bind(int(project.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "run_question_opt_ins");
                Ok((MemberId(f.number("member_id")?), f.named("kind")?))
            })
            .collect()
    }

    async fn set_run_question_opt_in(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        enabled: bool,
    ) -> StoreResult<bool> {
        if !RunQuestionDelivery::supports(kind) {
            return Ok(false);
        }
        let sql = if enabled {
            concat!(
                "INSERT INTO run_question_opt_ins (project_id, member_id, kind)
                 SELECT project_id, member_id, kind FROM notify_channels
                 WHERE project_id = ?1 AND member_id = ?2 AND kind = ?3 AND state = 'confirmed'
                 AND EXISTS (SELECT 1 FROM members WHERE project_id = ?1 AND id = ?2 AND removed_at IS NULL)
                 AND project_id NOT IN ", closed_projects!(),
                " ON CONFLICT DO NOTHING"
            )
        } else {
            "DELETE FROM run_question_opt_ins WHERE project_id = ?1 AND member_id = ?2 AND kind = ?3"
        };
        let statement = sqlx::query(sql)
            .bind(int(project.get())?)
            .bind(int(member.get())?)
            .bind(name(&kind)?);
        Ok(self.run(statement).await? > 0)
    }

    async fn run_question_delivery(
        &mut self,
        project: ProjectId,
        member: MemberId,
        hold: HoldId,
        kind: ChannelKind,
    ) -> StoreResult<Option<RunQuestionDelivery>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            run_question_columns!(),
            " FROM run_question_deliveries
             WHERE project_id = ?1 AND member_id = ?2 AND hold_id = ?3 AND kind = ?4
             AND project_id NOT IN ",
            closed_projects!()
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(int(hold.get())?)
        .bind(name(&kind)?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(run_question_delivery)
            .transpose()
    }

    async fn put_run_question_delivery(
        &mut self,
        project: ProjectId,
        record: &RunQuestionDelivery,
    ) -> StoreResult<bool> {
        if !RunQuestionDelivery::supports(record.kind)
            || record.message.is_some_and(|sent| {
                sent.id == 0 || !record.sent || record.kind != ChannelKind::Telegram
            })
        {
            return Ok(false);
        }
        let statement = sqlx::query(concat!(
            "INSERT INTO run_question_deliveries
                 (project_id, member_id, hold_id, kind, confirmed_at, attempts, next_try, sent,
                  bot_id, message_id)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10
             WHERE EXISTS (
                SELECT 1 FROM run_question_opt_ins o
                JOIN notify_channels c USING (project_id, member_id, kind)
                WHERE o.project_id = ?1 AND o.member_id = ?2 AND o.kind = ?4
                    AND c.state = 'confirmed' AND c.at = ?5 AND o.project_id NOT IN ",
            closed_projects!(),
            ") AND EXISTS (
                SELECT 1 FROM item_holds
                WHERE project_id = ?1 AND id = ?3 AND set_by = ?2
                    AND substr(source_key, 1, length(?11)) = ?11
                    AND json_extract(kind, '$.kind') = 'needs_person'
             )
             ON CONFLICT (project_id, member_id, hold_id, kind) DO UPDATE SET
                 attempts = excluded.attempts, next_try = excluded.next_try,
                 sent = excluded.sent, bot_id = excluded.bot_id,
                 message_id = excluded.message_id
             WHERE run_question_deliveries.confirmed_at = excluded.confirmed_at
                 AND run_question_deliveries.sent = 0
                 AND run_question_deliveries.attempts <= excluded.attempts
                 AND (run_question_deliveries.attempts != excluded.attempts
                      OR run_question_deliveries.next_try != excluded.next_try
                      OR run_question_deliveries.sent != excluded.sent)"
        ))
        .bind(int(project.get())?)
        .bind(int(record.member.get())?)
        .bind(int(record.hold.get())?)
        .bind(name(&record.kind)?)
        .bind(nanos(record.confirmed_at)?)
        .bind(i64::from(record.attempts))
        .bind(nanos(record.next_try)?)
        .bind(i64::from(record.sent))
        .bind(record.message.map(|sent| int(sent.bot)).transpose()?)
        .bind(record.message.map(|sent| int(sent.id)).transpose()?)
        .bind(SourceKey::run_question_member_scope(record.member));
        Ok(self.run(statement).await? > 0)
    }

    async fn run_question_telegram_reply(
        &mut self,
        project: ProjectId,
        member: MemberId,
        confirmed_at: OffsetDateTime,
        message: BotMessage,
    ) -> StoreResult<Option<RunQuestionDelivery>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            run_question_columns!(),
            " FROM run_question_deliveries
             WHERE project_id = ?1 AND member_id = ?2 AND confirmed_at = ?3
             AND bot_id = ?4 AND message_id = ?5 AND kind = 'telegram' AND sent = 1 AND project_id NOT IN ",
            closed_projects!()
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(nanos(confirmed_at)?)
        .bind(int(message.bot)?)
        .bind(int(message.id)?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(run_question_delivery)
            .transpose()
    }

    async fn run_question_telegram_pending_any_project(&mut self) -> StoreResult<bool> {
        let statement = sqlx::query(concat!(
            "SELECT 1 FROM run_question_deliveries
             WHERE kind = 'telegram' AND message_id IS NOT NULL AND sent = 1
             AND project_id NOT IN ",
            closed_projects!(),
            " LIMIT 1"
        ));
        Ok(self.optional(statement).await?.is_some())
    }

    async fn insert_notification(
        &mut self,
        project: ProjectId,
        record: &NotificationRecord,
    ) -> StoreResult<bool> {
        let (state, settled_at) = notification_columns(record.state)?;
        let statement = sqlx::query(
            "INSERT INTO notifications (project_id, id, member_id, subject, thread_id, \
             created_at, state, settled_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
             ON CONFLICT (project_id, member_id, subject) DO NOTHING",
        )
        .bind(int(project.get())?)
        .bind(int(record.id.get())?)
        .bind(int(record.member.get())?)
        .bind(record.subject.key())
        .bind(int(record.thread.get())?)
        .bind(nanos(record.created_at)?)
        .bind(state)
        .bind(settled_at);
        Ok(self.run(statement).await? > 0)
    }

    async fn notification(
        &mut self,
        project: ProjectId,
        id: NotificationId,
    ) -> StoreResult<Option<NotificationRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            notification_cols!(),
            " FROM notifications n WHERE n.project_id = ?1 AND n.id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(notification)
            .transpose()
    }

    async fn has_notification(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subject: NotifySubject,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "SELECT EXISTS (SELECT 1 FROM notifications \
             WHERE project_id = ?1 AND member_id = ?2 AND subject = ?3) AS held",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(subject.key());
        let row = self.one(statement).await?;
        Fields::of(&row, "notifications").flag("held")
    }

    async fn pending_notifications(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<NotificationRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            notification_cols!(),
            " FROM notifications n \
             WHERE n.project_id = ?1 AND n.state = 'pending' ORDER BY n.created_at, n.id"
        ))
        .bind(int(project.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(notification)
            .collect()
    }

    async fn set_notification_state(
        &mut self,
        project: ProjectId,
        id: NotificationId,
        state: NotificationState,
    ) -> StoreResult<bool> {
        let (name, settled_at) = notification_columns(state)?;
        let project = int(project.get())?;
        let id = int(id.get())?;
        let statement = sqlx::query(
            "UPDATE notifications SET state = ?3, settled_at = ?4 \
             WHERE project_id = ?1 AND id = ?2",
        )
        .bind(project)
        .bind(id)
        .bind(name)
        .bind(settled_at);
        if self.run(statement).await? == 0 {
            return Ok(false);
        }
        if state != NotificationState::Pending {
            let statement = sqlx::query(
                "DELETE FROM notification_sends \
                 WHERE project_id = ?1 AND notification_id = ?2 AND state = 'pending'",
            )
            .bind(project)
            .bind(id);
            self.run(statement).await?;
        }
        Ok(true)
    }

    async fn delete_settled_notifications_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64> {
        self.run(
            sqlx::query(
                "DELETE FROM run_question_send_times WHERE project_id = ?1 AND sent_at < ?2",
            )
            .bind(int(project.get())?)
            .bind(nanos(before)?),
        )
        .await?;
        let project = int(project.get())?;
        let before = nanos(before)?;
        let statement = sqlx::query(
            "DELETE FROM notification_sends WHERE project_id = ?1 AND notification_id IN \
             (SELECT id FROM notifications \
              WHERE project_id = ?1 AND state <> 'pending' AND settled_at < ?2)",
        )
        .bind(project)
        .bind(before);
        self.run(statement).await?;
        let statement = sqlx::query(
            "DELETE FROM notifications \
             WHERE project_id = ?1 AND state <> 'pending' AND settled_at < ?2",
        )
        .bind(project)
        .bind(before);
        self.run(statement).await
    }

    async fn insert_send(&mut self, project: ProjectId, record: &SendRecord) -> StoreResult<bool> {
        let columns = send_columns(&record.state)?;
        let statement = sqlx::query(
            "INSERT INTO notification_sends (project_id, notification_id, kind, state, attempts, \
             next_attempt_at, at, batch_id, reason) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
             ON CONFLICT (project_id, notification_id, kind) DO NOTHING",
        )
        .bind(int(project.get())?)
        .bind(int(record.notification.get())?)
        .bind(name(&record.kind)?)
        .bind(columns.state)
        .bind(i64::from(record.attempts))
        .bind(nanos(record.next_attempt_at)?)
        .bind(columns.at)
        .bind(columns.batch)
        .bind(columns.reason);
        Ok(self.run(statement).await? > 0)
    }

    async fn sends_of(
        &mut self,
        project: ProjectId,
        notification: NotificationId,
    ) -> StoreResult<Vec<SendRecord>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            send_cols!(),
            " FROM notification_sends s \
             WHERE s.project_id = ?1 AND s.notification_id = ?2 ORDER BY s.kind"
        ))
        .bind(int(project.get())?)
        .bind(int(notification.get())?);
        self.all(statement).await?.iter().map(send).collect()
    }

    async fn due_send_groups_any_project(
        &mut self,
        now: OffsetDateTime,
        limit: usize,
    ) -> StoreResult<Vec<SendGroup>> {
        let statement = sqlx::query(concat!(
            "SELECT s.project_id, n.member_id, s.kind, MIN(s.next_attempt_at) AS due_at \
             FROM notification_sends s \
             JOIN notifications n ON n.project_id = s.project_id AND n.id = s.notification_id \
             WHERE s.state = 'pending' AND s.next_attempt_at <= ?1 AND n.state = 'pending' \
             AND s.project_id NOT IN ",
            closed_projects!(),
            " GROUP BY s.project_id, n.member_id, s.kind \
             ORDER BY due_at, s.project_id, n.member_id, s.kind LIMIT ?2"
        ))
        .bind(nanos(now)?)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX));
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "notification_sends");
                Ok(SendGroup {
                    project: ProjectId(f.number("project_id")?),
                    member: MemberId(f.number("member_id")?),
                    kind: f.named("kind")?,
                })
            })
            .collect()
    }

    async fn due_sends_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        now: OffsetDateTime,
    ) -> StoreResult<Vec<DueSend>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            send_cols!(),
            ", ",
            prefixed_notification_cols!(),
            ", ",
            prefixed_thread_cols!(),
            " FROM notification_sends s \
             JOIN notifications n ON n.project_id = s.project_id AND n.id = s.notification_id \
             JOIN threads t ON t.project_id = n.project_id AND t.id = n.thread_id \
             WHERE s.project_id = ?1 AND n.member_id = ?2 AND s.kind = ?3 \
             AND s.state = 'pending' AND s.next_attempt_at <= ?4 AND n.state = 'pending' \
             ORDER BY s.next_attempt_at, s.notification_id"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(name(&kind)?)
        .bind(nanos(now)?);
        self.all(statement).await?.iter().map(due).collect()
    }

    async fn update_send(&mut self, project: ProjectId, record: &SendRecord) -> StoreResult<bool> {
        let columns = send_columns(&record.state)?;
        let statement = sqlx::query(
            "UPDATE notification_sends SET state = ?4, attempts = ?5, next_attempt_at = ?6, \
             at = ?7, batch_id = ?8, reason = ?9 \
             WHERE project_id = ?1 AND notification_id = ?2 AND kind = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(record.notification.get())?)
        .bind(name(&record.kind)?)
        .bind(columns.state)
        .bind(i64::from(record.attempts))
        .bind(nanos(record.next_attempt_at)?)
        .bind(columns.at)
        .bind(columns.batch)
        .bind(columns.reason);
        Ok(self.run(statement).await? > 0)
    }

    async fn delete_send(
        &mut self,
        project: ProjectId,
        notification: NotificationId,
        kind: ChannelKind,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM notification_sends \
             WHERE project_id = ?1 AND notification_id = ?2 AND kind = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(notification.get())?)
        .bind(name(&kind)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn sent_batches_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<OffsetDateTime>> {
        let statement = sqlx::query(
            "SELECT MIN(s.at) AS sent_at FROM notification_sends s
             JOIN notifications n ON n.project_id = s.project_id AND n.id = s.notification_id
             WHERE s.project_id = ?1 AND n.member_id = ?2 AND s.kind = ?3
             AND s.state = 'sent' AND s.at >= ?4
             GROUP BY s.batch_id
             UNION ALL
             SELECT sent_at FROM run_question_send_times
             WHERE project_id = ?1 AND member_id = ?2 AND kind = ?3 AND sent_at >= ?4
             ORDER BY sent_at",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(name(&kind)?)
        .bind(nanos(since)?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| Fields::of(row, "notification_sends").time("sent_at"))
            .collect()
    }

    async fn delete_pending_sends_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "DELETE FROM notification_sends \
             WHERE project_id = ?1 AND kind = ?3 AND state = 'pending' AND notification_id IN \
             (SELECT id FROM notifications WHERE project_id = ?1 AND member_id = ?2)",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(name(&kind)?);
        self.run(statement).await
    }
}
