//! Sending the open questions of runs to their members' channels.

use time::Duration;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::notify::{
    Batch, ChannelAddress, ChannelKind, NoticeText, NoticeTextLine, SEND_LEASE, SendNext,
    after_failure, decide_batch,
};

use super::channels::destination;
use super::{RunQuestion, RunQuestions};
use crate::error::AppError;
use crate::ports::Outgoing;
use crate::public_url::PublicUrl;
use crate::records::{RunQuestionDelivery, SendGroup};
use crate::use_cases::notify::break_channel;
use crate::work::Work;

impl RunQuestions {
    /// Sends due questions, reserving each attempt before contacting the channel.
    ///
    /// # Errors
    /// Returns a store error if the pass cannot be recorded.
    pub async fn send_pending(&self) -> Result<usize, AppError> {
        let Some(base) = &self.channels.base else {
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
                if !self.channels.available(kind) {
                    continue;
                }
                let Some(sender) = self.channels.registry.get(kind) else {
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
                        Ok(message) => {
                            row.sent = true;
                            row.message = message;
                            row.next_try = now;
                        }
                        Err(err) if err.kind.breaks_channel() => {
                            if destination(&mut work, member, kind).await?.is_some_and(
                                |(current, at)| current == address && at == row.confirmed_at,
                            ) {
                                break_channel(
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
