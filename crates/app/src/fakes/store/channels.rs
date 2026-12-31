//! The members' outside channels of the in-memory store.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::notify::{ChannelAddress, ChannelKind, MailAddress};

use super::MemoryTx;
use crate::ports::{ChannelRows, StoreError, StoreResult};
use crate::records::{ChannelRecord, ChannelState, InProject};
use crate::token::TokenHash;

#[async_trait]
impl ChannelRows for MemoryTx {
    async fn notify_projects(&mut self) -> StoreResult<Vec<ProjectId>> {
        let projects: BTreeSet<ProjectId> = self
            .work
            .channels
            .iter()
            .filter(|((p, _, _), c)| {
                matches!(c.state, ChannelState::Confirmed { .. }) && !self.work.is_closed(*p)
            })
            .map(|((p, _, _), _)| *p)
            .collect();
        Ok(projects.into_iter().collect())
    }

    async fn put_channel(
        &mut self,
        project: ProjectId,
        channel: &ChannelRecord,
    ) -> StoreResult<()> {
        let key = (project, channel.member, channel.kind);
        if let ChannelState::Pending { code, .. } = &channel.state {
            let taken = self.work.channels.iter().any(|(other, c)| {
                *other != key
                    && matches!(&c.state, ChannelState::Pending { code: theirs, .. } if theirs == code)
            });
            if taken {
                return Err(StoreError::Duplicate);
            }
        }
        if self
            .work
            .channels
            .get(&key)
            .is_some_and(|previous| link_of(previous) != link_of(channel))
        {
            self.work
                .remove_question_opt_in(project, channel.member, channel.kind);
        }
        self.work.channels.insert(key, channel.clone());
        Ok(())
    }

    async fn channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<ChannelRecord>> {
        let mut found: Vec<ChannelRecord> = self
            .work
            .channels
            .iter()
            .filter(|((p, m, _), _)| *p == project && *m == member)
            .map(|(_, c)| c.clone())
            .collect();
        found.sort_by_key(|c| c.kind.key());
        Ok(found)
    }

    async fn channels_signing_in(
        &mut self,
        mailbox: &MailAddress,
    ) -> StoreResult<Vec<InProject<ChannelRecord>>> {
        let is_theirs = |state: &ChannelState| {
            matches!(state, ChannelState::Confirmed { address, signs_in: true, .. }
                if MailAddress::parse(address.as_str()).is_ok_and(|a| a.is_same_mailbox(mailbox)))
        };
        let moved = |project: &ProjectId| {
            self.work
                .projects
                .get(project)
                .is_some_and(|p| p.moved.is_some())
        };
        Ok(self
            .work
            .channels
            .iter()
            .filter(|((project, _, _), channel)| is_theirs(&channel.state) && !moved(project))
            .map(|((project, _, _), channel)| InProject {
                project: *project,
                record: channel.clone(),
            })
            .collect())
    }

    async fn delete_channel(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool> {
        self.work.remove_question_opt_in(project, member, kind);
        Ok(self
            .work
            .channels
            .remove(&(project, member, kind))
            .is_some())
    }

    async fn delete_channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<u64> {
        self.work
            .remove_question_opt_in(project, member, ChannelKind::Email);
        self.work
            .remove_question_opt_in(project, member, ChannelKind::Telegram);
        let before = self.work.channels.len();
        self.work
            .channels
            .retain(|(p, m, _), _| !(*p == project && *m == member));
        self.work
            .codes_drawn
            .retain(|(p, m, _), _| !(*p == project && *m == member));
        Ok(u64::try_from(before - self.work.channels.len()).unwrap_or(u64::MAX))
    }

    async fn code_drawn_at(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<Option<OffsetDateTime>> {
        Ok(self.work.codes_drawn.get(&(project, member, kind)).copied())
    }

    async fn record_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        self.work.codes_drawn.insert((project, member, kind), at);
        Ok(())
    }

    async fn forget_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool> {
        Ok(self
            .work
            .codes_drawn
            .remove(&(project, member, kind))
            .is_some())
    }

    async fn members_confirmed_since(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, OffsetDateTime)>> {
        let mut since: BTreeMap<MemberId, OffsetDateTime> = BTreeMap::new();
        for ((p, m, _), channel) in &self.work.channels {
            if let (true, ChannelState::Confirmed { at, .. }) = (*p == project, &channel.state) {
                since
                    .entry(*m)
                    .and_modify(|earliest| *earliest = (*earliest).min(*at))
                    .or_insert(*at);
            }
        }
        Ok(since.into_iter().collect())
    }

    async fn pending_link_by_code_any_project(
        &mut self,
        code: &TokenHash,
    ) -> StoreResult<Option<InProject<ChannelRecord>>> {
        Ok(self
            .work
            .channels
            .iter()
            .find(|((p, _, kind), c)| {
                *kind == ChannelKind::Telegram
                    && matches!(&c.state, ChannelState::Pending { code: theirs, .. } if theirs == code)
                    && !self.work.is_closed(*p)
            })
            .map(|((p, _, _), c)| InProject {
                project: *p,
                record: c.clone(),
            }))
    }

    async fn unexpired_link_pending_any_project(
        &mut self,
        now: OffsetDateTime,
    ) -> StoreResult<bool> {
        Ok(self.work.channels.iter().any(|((p, _, kind), c)| {
            *kind == ChannelKind::Telegram
                && matches!(c.state, ChannelState::Pending { expires_at, .. } if expires_at > now)
                && !self.work.is_closed(*p)
        }))
    }

    async fn delete_expired_pending_channels(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<u64> {
        let before = self.work.channels.len();
        self.work.channels.retain(|(p, _, _), c| {
            !(*p == project
                && matches!(c.state, ChannelState::Pending { expires_at, .. } if expires_at <= now))
        });
        Ok(u64::try_from(before - self.work.channels.len()).unwrap_or(u64::MAX))
    }
}

/// What makes a channel the link a member asked for: a change of any of it withdraws what they allowed
/// it to carry.
fn link_of(
    channel: &ChannelRecord,
) -> (
    &'static str,
    Option<&ChannelAddress>,
    Option<OffsetDateTime>,
    OffsetDateTime,
) {
    let (state, address, at) = match &channel.state {
        ChannelState::Pending { address, .. } => ("pending", address.as_ref(), None),
        ChannelState::Confirmed { address, at, .. } => ("confirmed", Some(address), Some(*at)),
        ChannelState::Broken { address, at, .. } => ("broken", Some(address), Some(*at)),
    };
    (state, address, at, channel.created_at)
}
