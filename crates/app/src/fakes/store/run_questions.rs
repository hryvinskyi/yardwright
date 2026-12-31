//! The questions of runs that the in-memory store sends to members' channels.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{HoldId, MemberId, ProjectId};
use yw_domain::item::HoldKind;
use yw_domain::notify::ChannelKind;

use super::{MemoryTx, State};
use crate::ports::{RunQuestionRows, StoreError, StoreResult};
use crate::records::{BotMessage, ChannelState, RunQuestionDelivery, SourceKey};

impl State {
    /// Withdraws the member's wish to hear questions through the channel, and what was sent for it.
    pub(super) fn remove_question_opt_in(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> bool {
        self.run_question_deliveries
            .retain(|(p, m, _, k), _| (*p, *m, *k) != (project, member, kind));
        self.run_question_opt_ins.remove(&(project, member, kind))
    }
}

#[async_trait]
impl RunQuestionRows for MemoryTx {
    async fn run_question_opt_ins(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, ChannelKind)>> {
        if self.work.is_closed(project) {
            return Ok(Vec::new());
        }
        let mut enabled: Vec<_> = self
            .work
            .run_question_opt_ins
            .iter()
            .filter(|(p, _, _)| *p == project)
            .map(|(_, m, k)| (*m, *k))
            .collect();
        enabled.sort_by_key(|(member, kind)| (*member, kind.key()));
        Ok(enabled)
    }

    async fn set_run_question_opt_in(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        enabled: bool,
    ) -> StoreResult<bool> {
        let key = (project, member, kind);
        if !RunQuestionDelivery::supports(kind) {
            return Ok(false);
        }
        if enabled {
            let confirmed = self
                .work
                .channels
                .get(&key)
                .is_some_and(|channel| matches!(channel.state, ChannelState::Confirmed { .. }));
            let active = self
                .work
                .members
                .get(&(project, member))
                .is_some_and(|record| record.removed_at.is_none());
            Ok(confirmed
                && active
                && !self.work.is_closed(project)
                && self.work.run_question_opt_ins.insert(key))
        } else {
            Ok(self.work.remove_question_opt_in(project, member, kind))
        }
    }

    async fn run_question_delivery(
        &mut self,
        project: ProjectId,
        member: MemberId,
        hold: HoldId,
        kind: ChannelKind,
    ) -> StoreResult<Option<RunQuestionDelivery>> {
        if self.work.is_closed(project) {
            return Ok(None);
        }
        Ok(self
            .work
            .run_question_deliveries
            .get(&(project, member, hold, kind))
            .cloned())
    }

    async fn put_run_question_delivery(
        &mut self,
        project: ProjectId,
        record: &RunQuestionDelivery,
    ) -> StoreResult<bool> {
        let channel = (project, record.member, record.kind);
        if !RunQuestionDelivery::supports(record.kind)
            || record.message.is_some_and(|sent| {
                sent.id == 0 || !record.sent || record.kind != ChannelKind::Telegram
            })
            || self.work.is_closed(project)
            || !self.work.run_question_opt_ins.contains(&channel)
            || !matches!(self.work.channels.get(&channel).map(|row|&row.state),
                Some(ChannelState::Confirmed{at,..}) if *at == record.confirmed_at)
        {
            return Ok(false);
        }
        let scope = SourceKey::run_question_member_scope(record.member);
        let held = self.work.hold_keys.iter().any(|((p, k), id)| {
            *p == project && *id == record.hold && k.as_str().starts_with(&scope)
        }) && self
            .work
            .item_parts
            .iter()
            .filter(|((p, _), _)| *p == project)
            .any(|(_, parts)| {
                parts.holds.iter().any(|hold| {
                    hold.id == record.hold
                        && hold.set_by == record.member
                        && matches!(hold.kind, HoldKind::NeedsPerson(_))
                })
            });
        if !held {
            return Ok(false);
        }
        let key = (project, record.member, record.hold, record.kind);
        if self
            .work
            .run_question_deliveries
            .get(&key)
            .is_some_and(|saved| {
                saved.sent
                    || saved.attempts > record.attempts
                    || saved.confirmed_at != record.confirmed_at
                    || saved == record
            })
        {
            return Ok(false);
        }
        if record.message.is_some()
            && self
                .work
                .run_question_deliveries
                .iter()
                .any(|((p, member, hold, kind), saved)| {
                    *p == project
                        && *member == record.member
                        && *hold != record.hold
                        && *kind == record.kind
                        && saved.confirmed_at == record.confirmed_at
                        && saved.message == record.message
                })
        {
            return Err(StoreError::Duplicate);
        }
        if record.sent {
            self.work.run_question_send_times.push((
                project,
                record.member,
                record.kind,
                record.next_try,
            ));
        }
        self.work
            .run_question_deliveries
            .insert(key, record.clone());
        Ok(true)
    }

    async fn run_question_telegram_reply(
        &mut self,
        project: ProjectId,
        member: MemberId,
        confirmed_at: OffsetDateTime,
        message: BotMessage,
    ) -> StoreResult<Option<RunQuestionDelivery>> {
        if self.work.is_closed(project) {
            return Ok(None);
        }
        Ok(self
            .work
            .run_question_deliveries
            .iter()
            .find(|((p, m, _, k), delivery)| {
                *p == project
                    && *m == member
                    && *k == ChannelKind::Telegram
                    && delivery.sent
                    && delivery.confirmed_at == confirmed_at
                    && delivery.message == Some(message)
            })
            .map(|(_, delivery)| delivery.clone()))
    }

    async fn run_question_telegram_pending_any_project(&mut self) -> StoreResult<bool> {
        Ok(self
            .work
            .run_question_deliveries
            .iter()
            .any(|((project, _, _, kind), delivery)| {
                *kind == ChannelKind::Telegram
                    && delivery.sent
                    && delivery.message.is_some()
                    && !self.work.is_closed(*project)
            }))
    }
}
