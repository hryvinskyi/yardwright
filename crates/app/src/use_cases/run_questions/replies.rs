//! Answering a question by a direct reply to the message of the server's bot that asked it.

use yw_domain::item::ItemError;
use yw_domain::notify::ChannelKind;

use super::RunQuestions;
use super::channels::destination;
use crate::error::AppError;
use crate::ports::{LinkUpdate, StoreError};
use crate::use_cases::RunQuestionHold;
use crate::work::Work;

/// What the bot answers a reply it saved.
const ANSWER_SAVED: &str = "Answer saved in yw.";

/// What the bot answers a member's reply to a message that asks nothing any more.
const NOTHING_ASKED: &str = "Not saved: this message has no question that is still open. Open Questions in yw to see yours.";

/// What the bot answers a reply that differs from the answer already saved.
const ANSWERED_BEFORE: &str =
    "Not saved: this question already has an answer, and the first one stands.";

/// What the bot answers a reply that can be no answer.
const NO_ANSWER: &str =
    "Not saved: the answer is empty or too long. Reply to the question again with a shorter one.";

/// What the bot answers a reply yw refused for any other reason.
const NOT_SAVED: &str = "Not saved. Open the question in yw to answer it there.";

/// What came of a reply to one of the bot's messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TelegramReply {
    /// The bot says this of it.
    Answered(&'static str),
    /// It could not be saved, and the bot says why.
    Refused(&'static str),
    /// No member gets questions in this chat.
    Unknown,
    /// The store could not take it now: it has to come again.
    NotNow,
}

impl RunQuestions {
    /// Whether an open question of any project went out in a message that a reply answers.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn awaits_replies(&self) -> Result<bool, AppError> {
        let mut tx = self.store.read().await?;
        Ok(tx.run_question_telegram_pending_any_project().await?)
    }

    /// Takes a reply to one of the bot's messages.
    pub(crate) async fn take_reply(&self, update: &LinkUpdate) -> TelegramReply {
        let error = match self.answer_telegram(update).await {
            Ok(said) => return said.map_or(TelegramReply::Unknown, TelegramReply::Answered),
            Err(error) => error,
        };
        tracing::warn!(code = error.code(), "could not record a question reply");
        if matches!(
            error,
            AppError::Store(StoreError::Busy | StoreError::Backend(_))
        ) {
            return TelegramReply::NotNow;
        }
        TelegramReply::Refused(if matches!(error, AppError::RunNoteChanged) {
            ANSWERED_BEFORE
        } else if matches!(
            error,
            AppError::Item(ItemError::Note) | AppError::RunAnswerIncomplete
        ) {
            NO_ANSWER
        } else {
            NOT_SAVED
        })
    }

    /// Saves a reply as the answer to the question its message asked, for the member whose chat
    /// it came from. What the bot says of it; `None` in a chat where no member gets questions.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails, and the refusal of a text that can be no answer
    /// or differs from the one saved.
    async fn answer_telegram(&self, update: &LinkUpdate) -> Result<Option<&'static str>, AppError> {
        let kind = ChannelKind::Telegram;
        let Some(message) = update
            .reply_to
            .filter(|_| update.private && self.channels.available(kind))
        else {
            return Ok(None);
        };
        let mut said = None;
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
                said = Some(NOTHING_ASKED);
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
                    return Ok(said);
                };
                let Ok(turn) = RunQuestionHold::parse(&q.run, q.turn) else {
                    return Ok(said);
                };
                self.record(work, member, q.item, &turn, update.text.clone().into())
                    .await?;
                return Ok(Some(ANSWER_SAVED));
            }
        }
        Ok(said)
    }
}
