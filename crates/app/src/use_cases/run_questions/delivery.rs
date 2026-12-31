//! Delivery and direct replies for the active question holds.
use super::{RunQuestion, RunQuestions};
use crate::{
    actor::Actor,
    dependencies::Dependencies,
    error::AppError,
    ports::{ChannelRegistry, LinkUpdate, Outgoing},
    public_url::PublicUrl,
    records::{ChannelState, RunQuestionDelivery, SendGroup},
    use_cases::RunQuestionHold,
    work::Work,
};
use std::sync::Arc;
use time::{Duration, OffsetDateTime};
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::notify::{
    Batch, ChannelAddress, ChannelKind, NoticeText, NoticeTextLine, SEND_LEASE, SendNext,
    after_failure, decide_batch,
};

/// What came of a reply to one of the bot's messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TelegramReply {
    /// The answer is stored with its question, by this reply or by the same one before.
    Saved,
    /// Its member gets questions in this chat, but the message asks nothing that is still open.
    NotSaved,
    /// No member gets questions in this chat.
    Unknown,
}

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

pub(super) struct Channels {
    registry: Arc<ChannelRegistry>,
    base: Option<PublicUrl>,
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
    fn available(&self, kind: ChannelKind) -> bool {
        self.base.is_some()
            && self.registry.get(kind).is_some()
            && match kind {
                ChannelKind::Telegram => self.inbox,
                ChannelKind::Email => true,
                ChannelKind::Slack => false,
            }
    }
}

async fn destination(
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
            if self.delivery.available(kind) || enabled.contains(&(actor.member, kind)) {
                result.push(QuestionChannel {
                    kind,
                    enabled: enabled.contains(&(actor.member, kind)),
                    confirmed: self.delivery.available(kind)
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
                && (!self.delivery.available(kind)
                    || destination(&mut work, actor.member, kind).await?.is_none())
        {
            return Err(AppError::ChannelUnavailable);
        }
        let project = work.project_id();
        work.set_run_question_opt_in(project, actor.member, kind, enabled)
            .await?;
        work.commit_quietly().await
    }

    /// Sends due questions, reserving each attempt before contacting the channel.
    ///
    /// # Errors
    /// Returns a store error if the pass cannot be recorded.
    pub async fn send_pending(&self) -> Result<usize, AppError> {
        let Some(base) = &self.delivery.base else {
            return Ok(0);
        };
        let mut count = 0;
        let projects = self.store.read().await?.notify_projects().await?;
        let mut budget = 10;
        for project in projects {
            let subscriptions = self
                .store
                .read()
                .await?
                .run_question_opt_ins(project)
                .await?;
            for (member, kind) in subscriptions {
                if !self.delivery.available(kind) {
                    continue;
                }
                let Some(sender) = self.delivery.registry.get(kind) else {
                    continue;
                };
                while budget > 0 {
                    let Some((mut row, address, q)) = self.reserve(project, member, kind).await?
                    else {
                        break;
                    };
                    budget -= 1;
                    let notice = notice(base, &q, kind);
                    let result = sender.send_question(&address, &notice).await;
                    let now = self.clock.now();
                    let mut work = Work::begin_finishing(&*self.store, project, None).await?;
                    match result {
                        Ok(receipt)
                            if kind == ChannelKind::Email
                                || receipt.is_some_and(|sent| sent.id > 0) =>
                        {
                            row.sent = true;
                            row.message = if kind == ChannelKind::Telegram {
                                receipt
                            } else {
                                None
                            };
                            row.next_try = now;
                        }
                        Ok(_) => row.attempts = 6,
                        Err(err) if err.kind.breaks_channel() => {
                            if destination(&mut work, member, kind).await?.is_some_and(
                                |(current, at)| current == address && at == row.confirmed_at,
                            ) {
                                crate::use_cases::notify::break_channel(
                                    &mut work,
                                    SendGroup {
                                        project,
                                        member,
                                        kind,
                                    },
                                    &address,
                                    err,
                                    now,
                                )
                                .await?;
                            }
                            work.commit_quietly().await?;
                            break;
                        }
                        Err(err) => match after_failure(row.attempts, err.kind, now) {
                            SendNext::RetryAt(at) => row.next_try = at,
                            SendNext::GiveUp => row.attempts = 6,
                        },
                    }
                    if work.put_run_question_delivery(project, &row).await? && row.sent {
                        count += 1;
                    }
                    work.commit_quietly().await?;
                }
                if budget == 0 {
                    return Ok(count);
                }
            }
        }
        Ok(count)
    }

    async fn reserve(
        &self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> Result<Option<(RunQuestionDelivery, ChannelAddress, RunQuestion)>, AppError> {
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let Some((address, confirmed_at)) = destination(&mut work, member, kind).await? else {
            return Ok(None);
        };
        let now = self.clock.now();
        let sent = work
            .sent_batches_since(project, member, kind, now - Duration::hours(1))
            .await?;
        if matches!(decide_batch(&sent, now), Batch::WaitUntil(_)) {
            return Ok(None);
        }
        for q in Self::questions(&mut work, member)
            .await?
            .into_iter()
            .filter(|q| q.answer.is_none())
        {
            let hold = q.hold;
            let mut row = work
                .run_question_delivery(project, member, hold, kind)
                .await?
                .unwrap_or(RunQuestionDelivery {
                    member,
                    hold,
                    kind,
                    confirmed_at,
                    attempts: 0,
                    next_try: now,
                    sent: false,
                    message: None,
                });
            if row.sent
                || row.confirmed_at != confirmed_at
                || row.next_try > now
                || row.attempts >= 6
            {
                continue;
            }
            row.attempts += 1;
            row.next_try = now + SEND_LEASE;
            if work.put_run_question_delivery(project, &row).await? {
                work.commit_quietly().await?;
                return Ok(Some((row, address, q)));
            }
        }
        Ok(None)
    }

    /// Saves a reply as the answer to the question its message asked, for the member whose chat
    /// it came from.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails, and the refusal of a text that can be no answer
    /// or differs from the one saved.
    pub(crate) async fn answer_telegram(
        &self,
        update: &LinkUpdate,
    ) -> Result<TelegramReply, AppError> {
        let kind = ChannelKind::Telegram;
        let Some(message) = update
            .reply_to
            .filter(|_| update.private && self.delivery.available(kind))
        else {
            return Ok(TelegramReply::Unknown);
        };
        let mut reply = TelegramReply::Unknown;
        let projects = self.store.read().await?.notify_projects().await?;
        for project in projects {
            let subscriptions = self
                .store
                .read()
                .await?
                .run_question_opt_ins(project)
                .await?;
            for (member, channel) in subscriptions {
                if channel != kind {
                    continue;
                }
                let mut work = Work::begin_finishing(&*self.store, project, Some(member)).await?;
                let Some((chat, at)) = destination(&mut work, member, kind).await? else {
                    continue;
                };
                if chat != update.chat || update.sent_at.unix_timestamp() < at.unix_timestamp() {
                    continue;
                }
                reply = TelegramReply::NotSaved;
                let Some(row) = work
                    .run_question_telegram_reply(project, member, at, message)
                    .await?
                else {
                    continue;
                };
                let Some(q) = Self::questions(&mut work, member)
                    .await?
                    .into_iter()
                    .find(|q| q.hold == row.hold)
                else {
                    return Ok(reply);
                };
                let Ok(turn) = RunQuestionHold::parse(&q.run, q.turn) else {
                    return Ok(reply);
                };
                self.record(work, member, q.item, &turn, update.text.clone().into())
                    .await?;
                return Ok(TelegramReply::Saved);
            }
        }
        Ok(reply)
    }
}

fn notice(base: &PublicUrl, q: &RunQuestion, kind: ChannelKind) -> Outgoing {
    let headline = if kind == ChannelKind::Telegram {
        "Reply to this message or open the question in yw (the project can read the answer)"
    } else {
        "Open the question in yw to answer"
    };
    let subject = if q.question.chars().count() > 500 {
        format!("{}…", q.question.chars().take(499).collect::<String>())
    } else {
        q.question.clone()
    };
    Outgoing::Notice {
        base: base.clone(),
        text: NoticeText {
            title: format!("yw · #{} needs your answer", q.item),
            lines: vec![NoticeTextLine {
                headline: headline.into(),
                subject,
                path: format!("/ui/questions#turn-{}-{}-{}", q.item, q.run, q.turn),
            }],
            more: 0,
        },
    }
}
