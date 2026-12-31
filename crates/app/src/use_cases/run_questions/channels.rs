//! On which of their channels a person wants the questions of their runs.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::ids::MemberId;
use yw_domain::notify::{ChannelAddress, ChannelKind};

use super::RunQuestions;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::ChannelRegistry;
use crate::public_url::PublicUrl;
use crate::records::ChannelState;
use crate::work::Work;

/// A member's preference for a configured question channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestionChannel {
    /// Where the question would go.
    pub kind: ChannelKind,
    /// Whether this member requested delivery.
    pub enabled: bool,
    /// Whether the member has confirmed the address.
    pub confirmed: bool,
}

/// The channels of the server that questions go to.
pub(super) struct Channels {
    pub(super) registry: Arc<ChannelRegistry>,
    pub(super) base: Option<PublicUrl>,
    inbox: bool,
}

impl Channels {
    pub(super) fn new(deps: &Dependencies) -> Self {
        Self {
            registry: deps.channels.clone(),
            base: deps.public_url.clone(),
            inbox: deps.link_inbox.is_some(),
        }
    }

    pub(super) fn available(&self, kind: ChannelKind) -> bool {
        self.base.is_some()
            && self.registry.get(kind).is_some()
            && match kind {
                ChannelKind::Telegram => self.inbox,
                ChannelKind::Email => true,
                ChannelKind::Slack => false,
            }
    }
}

/// The address of a member who may be asked there, and when they confirmed it.
pub(super) async fn destination(
    work: &mut Work,
    member: MemberId,
    kind: ChannelKind,
) -> Result<Option<(ChannelAddress, OffsetDateTime)>, AppError> {
    let project = work.project_id();
    if !work
        .member(project, member)
        .await?
        .is_some_and(|m| m.is_present() && m.role.is_person())
        || !work
            .project(project)
            .await?
            .is_some_and(|p| p.closed().is_none())
    {
        return Ok(None);
    }
    Ok(work
        .channels_of(project, member)
        .await?
        .into_iter()
        .find(|c| c.kind == kind)
        .and_then(|c| match c.state {
            ChannelState::Confirmed { address, at, .. } => Some((address, at)),
            ChannelState::Pending { .. } | ChannelState::Broken { .. } => None,
        }))
}

impl RunQuestions {
    /// Lists available destinations for this person.
    ///
    /// # Errors
    /// Returns an error on invalid membership or a store failure.
    pub async fn preferences(&self, actor: &Actor) -> Result<Vec<QuestionChannel>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let project = work.project_id();
        let enabled = work.run_question_opt_ins(project).await?;
        let mut result = Vec::new();
        for kind in [ChannelKind::Telegram, ChannelKind::Email] {
            if self.channels.available(kind) || enabled.contains(&(actor.member, kind)) {
                result.push(QuestionChannel {
                    kind,
                    enabled: enabled.contains(&(actor.member, kind)),
                    confirmed: self.channels.available(kind)
                        && destination(&mut work, actor.member, kind).await?.is_some(),
                });
            }
        }
        Ok(result)
    }

    /// Requests or cancels delivery for this person.
    ///
    /// # Errors
    /// Rejects unavailable or unconfirmed destinations, invalid membership, a project that takes no
    /// changes and store errors.
    pub async fn set_preference(
        &self,
        actor: &Actor,
        kind: ChannelKind,
        enabled: bool,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        work.require_here().await?;
        if kind == ChannelKind::Slack
            || enabled
                && (!self.channels.available(kind)
                    || destination(&mut work, actor.member, kind).await?.is_none())
        {
            return Err(AppError::ChannelUnavailable);
        }
        let project = work.project_id();
        work.set_run_question_opt_in(project, actor.member, kind, enabled)
            .await?;
        work.commit_quietly().await
    }
}
