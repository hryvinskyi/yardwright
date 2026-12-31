//! The questions of runs that go to members' outside channels: who wants them where, and the delivery of
//! each.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{RunQuestionRows, StoreResult};
use yw_app::records::{BotMessage, RunQuestionDelivery, SourceKey};
use yw_domain::ids::{HoldId, MemberId, ProjectId};
use yw_domain::notify::ChannelKind;

use crate::SqliteTx;
use crate::codec::{Fields, int, name, nanos};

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
        attempts: f.count("attempts")?,
        next_try: f.time("next_try")?,
        sent: f.flag("sent")?,
        message: f
            .opt_number("bot_id")?
            .zip(f.opt_number("message_id")?)
            .map(|(bot, id)| BotMessage { bot, id }),
    })
}

#[async_trait]
impl RunQuestionRows for SqliteTx {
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
}
