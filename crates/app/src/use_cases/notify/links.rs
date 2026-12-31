//! Linking a chat to a member by the code they send the server's bot from it.

use std::sync::Arc;

use yw_domain::ids::ProjectId;
use yw_domain::item::ItemError;
use yw_domain::message::{Author, Importance, Recipients};
use yw_domain::notify::{
    ChannelKind, ConfirmCode, link_refused_text, linked_text, message_can_carry_a_code,
};
use yw_domain::project::ProjectSlug;

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{
    ChannelRegistry, Clock, EventNotifier, IdGen, LinkInbox, LinkUpdate, Outgoing, Store,
    StoreError, TokenHasher,
};
use crate::records::{ChannelRecord, ChannelState};
use crate::use_cases::run_questions::TelegramReply;
use crate::use_cases::writing::{Posted, SystemPost, system_body};
use crate::work::Work;

/// The command a message starts with to link its chat.
const START: &str = "/start";

/// The most batches of the inbox one pass takes, so that a chat that never stops writing cannot
/// hold it.
const MOST_BATCHES: usize = 5;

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

/// What one pass did.
#[derive(Debug, Default)]
pub struct LinkReport {
    /// How many messages the inbox handed out.
    pub read: usize,
    /// How many messages were sent too long ago to carry a code still valid; each is left
    /// unanswered.
    pub stale: usize,
    /// How many chats were linked.
    pub linked: usize,
    /// How many link commands were refused.
    pub refused: usize,
    /// How many messages failed to save or process.
    pub failed: usize,
    /// Whether reading or acknowledging inbox updates failed.
    pub inbox_failed: bool,
}

/// Reads the bot's inbox, batch by batch, when a link waits somewhere for its code or a question
/// for its answer. A direct reply to a message that asked a member a question, from the chat that
/// is theirs, is saved as the answer, and the bot says whether it was; a reply from a chat where no
/// member gets questions is left unanswered. A message is confirmed to the channel only once it is
/// dealt with, so one the store could not save comes again with the next pass.
///
/// The bot also answers every message that asks to link its chat. A message of the form `/start <code>` from a person's own
/// chat with the bot, whose code is that of a pending link still valid of a member still in their
/// project, makes that chat the member's confirmed channel, and the bot says so in it; in the same
/// transaction yw writes the member, in yw, that a chat was linked and how to remove it, since
/// whoever holds a code can link a chat of their own. Any other
/// `/start` is refused in the chat it came from: a code unknown or expired, no code at all, or a
/// chat that is not one person's, since everyone in a group would read what yw sends there; a
/// refused code stays pending. Every other message is left unanswered, and so is a link command the
/// store fails on, which is logged. A link command sent longer ago than a code lives can carry no
/// code still valid, so it is neither linked nor answered: the inbox may hand out again, after a
/// restart, messages it handed out before. The service runs it on a schedule; it acts for nobody.
pub struct TakeChannelLinks {
    questions: crate::use_cases::RunQuestions,
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    hasher: Arc<dyn TokenHasher>,
    notifier: Arc<dyn EventNotifier>,
    channels: Arc<ChannelRegistry>,
    link_inbox: Option<Arc<dyn LinkInbox>>,
}

/// What the bot answers a link command.
enum Answer {
    /// The chat was linked; the text says so.
    Linked(String),
    /// The command links nothing.
    Refused,
}

impl TakeChannelLinks {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            questions: crate::use_cases::RunQuestions::new(deps),
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            hasher: deps.hasher.clone(),
            notifier: deps.notifier.clone(),
            channels: deps.channels.clone(),
            link_inbox: deps.link_inbox.clone(),
        }
    }

    /// Runs one pass.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails before the inbox is read; a failed read of the
    /// inbox, and a failure on one message, are in the report.
    pub async fn execute(&self) -> Result<LinkReport, AppError> {
        let mut report = LinkReport::default();
        let Some(inbox) = &self.link_inbox else {
            return Ok(report);
        };
        let mut tx = self.store.read().await?;
        let waiting = tx
            .unexpired_link_pending_any_project(self.clock.now())
            .await?
            || tx.run_question_telegram_pending_any_project().await?;
        drop(tx);
        if !waiting {
            return Ok(report);
        }
        for _ in 0..MOST_BATCHES {
            if !self.take_batch(&**inbox, &mut report).await {
                break;
            }
        }
        Ok(report)
    }

    /// Takes one batch of the inbox; whether another may follow it.
    async fn take_batch(&self, inbox: &dyn LinkInbox, report: &mut LinkReport) -> bool {
        let updates = match inbox.updates().await {
            Ok(updates) => updates,
            Err(failure) => {
                tracing::warn!(reason = %failure.reason, "the bot's messages could not be read");
                report.inbox_failed = true;
                return false;
            }
        };
        let now = self.clock.now();
        let mut through = None;
        let mut all = true;
        for update in updates {
            if let Some(message) = update.message
                && !self.process(&message, now, report).await
            {
                all = false;
                break;
            }
            through = Some(update.position);
        }
        let Some(position) = through else {
            return false;
        };
        if let Err(failure) = inbox.acknowledge(position).await {
            tracing::warn!(reason = %failure.reason, "the bot's messages could not be acknowledged");
            report.inbox_failed = true;
            return false;
        }
        all
    }

    /// Processes a message, returning false when it must remain in the inbox for retry.
    async fn process(
        &self,
        update: &LinkUpdate,
        now: time::OffsetDateTime,
        report: &mut LinkReport,
    ) -> bool {
        report.read += 1;
        let code = start_code(&update.text);
        if update.reply_to.is_some() && code.is_none() {
            let text = match self.questions.answer_telegram(update).await {
                Ok(TelegramReply::Saved) => ANSWER_SAVED,
                Ok(TelegramReply::NotSaved) => NOTHING_ASKED,
                Ok(TelegramReply::Unknown) => return true,
                Err(error) => {
                    tracing::warn!(code = error.code(), "could not record a question reply");
                    report.failed += 1;
                    if matches!(
                        error,
                        AppError::Store(StoreError::Busy | StoreError::Backend(_))
                    ) {
                        return false;
                    }
                    if matches!(error, AppError::RunNoteChanged) {
                        ANSWERED_BEFORE
                    } else if matches!(
                        error,
                        AppError::Item(ItemError::Note) | AppError::RunAnswerIncomplete
                    ) {
                        NO_ANSWER
                    } else {
                        NOT_SAVED
                    }
                }
            };
            self.reply(update, text.to_owned()).await;
            return true;
        }
        if !message_can_carry_a_code(update.sent_at, now) {
            report.stale += 1;
            return true;
        }
        let Some(code) = code else {
            return true;
        };
        let answer = match code {
            Some(code) if update.private => match self.link(update, &code).await {
                Ok(answer) => answer,
                Err(failed) => {
                    tracing::warn!(
                        project = failed.project.map(|project| project.to_string()).as_deref(),
                        channel = %update.chat.kind(),
                        error = failed.code,
                        "a chat could not be linked"
                    );
                    report.failed += 1;
                    return true;
                }
            },
            _ => Answer::Refused,
        };
        let text = match answer {
            Answer::Linked(text) => {
                report.linked += 1;
                text
            }
            Answer::Refused => {
                report.refused += 1;
                link_refused_text()
            }
        };
        self.reply(update, text).await;
        true
    }

    /// Links the update's chat to the member whose pending link this code is, when it still may
    /// be.
    async fn link(&self, update: &LinkUpdate, code: &ConfirmCode) -> Result<Answer, LinkFailed> {
        let unknown = |error: AppError| LinkFailed {
            project: None,
            code: error.code(),
        };
        let hash = self.hasher.hash_code(code);
        let mut tx = self.store.begin().await.map_err(|e| unknown(e.into()))?;
        let found = tx
            .pending_link_by_code_any_project(&hash)
            .await
            .map_err(|e| unknown(e.into()))?;
        let Some(found) = found else {
            return Ok(Answer::Refused);
        };
        let project = found.project;
        match self
            .confirm(Work::adopt(tx, project), found.record, update)
            .await
        {
            Err(error) if error.takes_no_changes() => Ok(Answer::Refused),
            confirmed => confirmed.map_err(|error| LinkFailed {
                project: Some(project),
                code: error.code(),
            }),
        }
    }

    /// Confirms `channel` at the update's chat when its code is still valid, of a member still in
    /// the project, for the chat's kind of channel; and writes the member that it was linked.
    async fn confirm(
        &self,
        mut work: Work,
        channel: ChannelRecord,
        update: &LinkUpdate,
    ) -> Result<Answer, AppError> {
        let now = self.clock.now();
        let project_id = work.project_id();
        let valid =
            matches!(channel.state, ChannelState::Pending { expires_at, .. } if now < expires_at);
        let member = work.member(project_id, channel.member).await?;
        let project = work.project(project_id).await?;
        let (true, true, Some(member), Some(project)) = (
            valid,
            channel.kind == update.chat.kind(),
            member.filter(|member| member.is_present()),
            project,
        ) else {
            return Ok(Answer::Refused);
        };
        let linked = ChannelRecord {
            state: ChannelState::Confirmed {
                address: update.chat.clone(),
                at: now,
                signs_in: false,
            },
            ..channel
        };
        work.put_channel(project_id, &linked).await?;
        let note = LinkedNote {
            kind: linked.kind,
            project: &project.slug,
        };
        SystemPost {
            ids: Posted::next(&*self.ids),
            subject: note.subject(),
            item: None,
            on_behalf_of: Author::System,
            to: Recipients::members([linked.member].into())?,
            body: system_body(&note.lead(), None)?,
            importance: Importance::Normal,
            ack_required: false,
        }
        .send(&mut work, now)
        .await?;
        work.commit(&*self.notifier).await?;
        Ok(Answer::Linked(linked_text(&project.slug, &member.handle)))
    }

    /// Sends the bot's answer to the chat; a reply that does not go out is logged and dropped.
    async fn reply(&self, update: &LinkUpdate, text: String) {
        let kind = update.chat.kind();
        let Some(sender) = self.channels.get(kind) else {
            return;
        };
        if let Err(failure) = sender.send(&update.chat, &Outgoing::Plain(text)).await {
            tracing::warn!(
                channel = %kind,
                reason = %failure.reason,
                "the bot's reply was not sent"
            );
        }
    }
}

/// A link command the store failed on.
struct LinkFailed {
    /// The project of its code, once that was found.
    project: Option<ProjectId>,
    /// The failure's stable code.
    code: &'static str,
}

/// What yw writes a member whose chat was just linked: the project and how to remove the chat,
/// and neither the chat nor the code.
struct LinkedNote<'a> {
    /// The kind of the channel linked.
    kind: ChannelKind,
    /// The project it was linked in.
    project: &'a ProjectSlug,
}

impl LinkedNote<'_> {
    /// The conversation's subject.
    fn subject(&self) -> String {
        format!(
            "A chat was linked to your notifications in {}",
            self.project
        )
    }

    /// The message: what was linked where, and the command that removes it.
    fn lead(&self) -> String {
        format!(
            "A chat was linked to your yw notifications in {project}: yw tells you there when something waits for you. If it was not you, remove it with `yw notify off {kind}`.",
            kind = self.kind,
            project = self.project,
        )
    }
}

/// The code of a link command: `None` for a message that is no link command, `Some(None)` for
/// one with no code, or one whose code is no code yw makes.
fn start_code(text: &str) -> Option<Option<ConfirmCode>> {
    let text = text.trim();
    let (command, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    (command == START).then(|| ConfirmCode::parse(rest.trim()).ok())
}
