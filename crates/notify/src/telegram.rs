//! The Telegram channel: the server's bot sends to a member's linked chat and reads the messages
//! that link a chat or answer a question.
//!
//! The bot's token is part of every request's URL, so no error of the HTTP client is kept or
//! printed here: each is turned into a failure category at once.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::ports::{
    ChannelSender, FailureReason, InboxUpdate, LinkInbox, LinkUpdate, Outgoing, SendFailure,
};
use yw_app::public_url::PublicUrl;
use yw_app::records::BotMessage;
use yw_domain::notify::{ChannelAddress, ChannelKind, NoticeText};

use crate::http::{api_base, client, no_answer};
use crate::{NotifyError, Secret, address_gone, permanent, transient};

/// Telegram's Bot API.
pub const TELEGRAM_API: &str = "https://api.telegram.org";

/// The most characters a Telegram text of yw holds, below the 4096 Telegram refuses for good
/// above.
const TELEGRAM_MAX_CHARS: usize = 4000;

/// The server's Telegram bot, shared by the sender and the inbox.
#[derive(Clone)]
pub struct TelegramBot {
    inner: Arc<Bot>,
}

/// What a bot's calls need.
struct Bot {
    api: String,
    token: Secret,
    name: String,
    http: reqwest::Client,
}

impl TelegramBot {
    /// The bot of `token`, reached at the Bot API at `api` ([`TELEGRAM_API`] for Telegram
    /// itself), whose username is `name`.
    ///
    /// # Errors
    /// [`NotifyError::Api`] when `api` is no `http://` or `https://` URL, and
    /// [`NotifyError::HttpClient`] when the client cannot be set up.
    pub fn new(api: &str, token: Secret, name: String) -> Result<Self, NotifyError> {
        Ok(Self {
            inner: Arc::new(Bot {
                api: api_base(api)?,
                token,
                name,
                http: client()?,
            }),
        })
    }

    /// The sender of the bot's messages.
    pub fn sender(&self) -> TelegramSender {
        TelegramSender {
            bot: Arc::clone(&self.inner),
        }
    }

    /// The inbox of the bot's messages, which reads from the first one Telegram still holds.
    pub fn inbox(&self) -> TelegramInbox {
        TelegramInbox {
            bot: Arc::clone(&self.inner),
            offset: Mutex::new(0),
        }
    }
}

impl fmt::Debug for TelegramBot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TelegramBot")
    }
}

impl Bot {
    /// Calls `method` with `body`, and answers the status and the body of Telegram's answer.
    async fn call(&self, method: &str, body: &impl Serialize) -> Result<Answer, SendFailure> {
        let url = format!("{}/bot{}/{method}", self.api, self.token.expose());
        let answer = self
            .http
            .post(url)
            .json(body)
            .send()
            .await
            .map_err(|error| no_answer(&error))?;
        let status = answer.status().as_u16();
        let body = answer.bytes().await.map_err(|error| no_answer(&error))?;
        refusal_of(status, &body)?;
        Ok(Answer {
            body: body.to_vec(),
        })
    }
}

/// The body of an answer Telegram gave with success.
struct Answer {
    body: Vec<u8>,
}

/// The refusal Telegram's answer of `status` with `body` carries; `Ok` for a success.
fn refusal_of(status: u16, body: &[u8]) -> Result<(), SendFailure> {
    match status {
        200..=299 => Ok(()),
        429 => Err(transient(FailureReason::Http429)),
        500..=599 => Err(transient(FailureReason::Http5xx)),
        401 => Err(permanent(FailureReason::Credentials)),
        403 => Err(address_gone()),
        400 if says_chat_not_found(body) => Err(address_gone()),
        400..=499 => Err(permanent(FailureReason::Http4xx)),
        _ => Err(permanent(FailureReason::Refused)),
    }
}

/// Whether Telegram's refusal says the chat does not exist.
fn says_chat_not_found(body: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Refusal {
        #[serde(default)]
        description: String,
    }
    serde_json::from_slice::<Refusal>(body).is_ok_and(|refusal| {
        refusal
            .description
            .to_lowercase()
            .contains("chat not found")
    })
}

/// Sends the bot's messages to a chat, as plain text.
pub struct TelegramSender {
    bot: Arc<Bot>,
}

impl fmt::Debug for TelegramSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TelegramSender")
    }
}

/// The body of a `sendMessage` call. Without a parse mode Telegram shows the text as it is, so
/// nothing a member wrote needs escaping.
#[derive(Serialize)]
struct SendMessage<'a> {
    chat_id: i64,
    text: &'a str,
    link_preview_options: LinkPreview,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply_markup: Option<ForceReply>,
}

#[derive(Serialize)]
struct ForceReply {
    force_reply: bool,
}

#[derive(Deserialize)]
struct MessageAnswer {
    ok: bool,
    result: MessageReceipt,
}

#[derive(Deserialize)]
struct MessageReceipt {
    message_id: i64,
    chat: Chat,
    #[serde(default)]
    from: Option<User>,
}

#[derive(Serialize)]
struct LinkPreview {
    is_disabled: bool,
}

impl TelegramSender {
    async fn send_message(
        &self,
        to: &ChannelAddress,
        what: &Outgoing,
        question: bool,
    ) -> Result<(i64, Answer), SendFailure> {
        let chat_id = to
            .as_str()
            .parse::<i64>()
            .map_err(|_| permanent(FailureReason::Refused))?;
        if question && chat_id <= 0 {
            return Err(permanent(FailureReason::Refused));
        }
        let text = match what {
            Outgoing::Notice { text, base } => notice_text(text, base),
            Outgoing::Plain(text) => text.clone(),
        };
        let answer = self
            .bot
            .call(
                "sendMessage",
                &SendMessage {
                    chat_id,
                    text: &text,
                    link_preview_options: LinkPreview { is_disabled: true },
                    reply_markup: question.then_some(ForceReply { force_reply: true }),
                },
            )
            .await?;
        Ok((chat_id, answer))
    }
}

#[async_trait]
impl ChannelSender for TelegramSender {
    fn kind(&self) -> ChannelKind {
        ChannelKind::Telegram
    }

    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure> {
        self.send_message(to, what, false).await.map(|_| ())
    }

    async fn send_question(
        &self,
        to: &ChannelAddress,
        what: &Outgoing,
    ) -> Result<Option<BotMessage>, SendFailure> {
        let (chat_id, answer) = self.send_message(to, what, true).await?;
        let sent: MessageAnswer =
            serde_json::from_slice(&answer.body).map_err(|_| permanent(FailureReason::Refused))?;
        if !sent.ok || sent.result.chat.id != chat_id || sent.result.chat.kind != "private" {
            return Err(permanent(FailureReason::Refused));
        }
        sent.result
            .from
            .and_then(|sender| sender.message(sent.result.message_id))
            .map(Some)
            .ok_or_else(|| permanent(FailureReason::Refused))
    }
}

fn positive(id: i64) -> Option<u64> {
    u64::try_from(id).ok().filter(|id| *id != 0)
}

/// The Telegram text of a notice, fitted to [`TELEGRAM_MAX_CHARS`]: the title, then per thing
/// that waits its headline and subject on one line and its link on the next, then the count of
/// the rest.
fn notice_text(text: &NoticeText, base: &PublicUrl) -> String {
    let fitted = text
        .clone()
        .fit(TELEGRAM_MAX_CHARS, base.as_str().chars().count());
    let mut out = fitted.title.clone();
    for line in &fitted.lines {
        out.push_str(&format!(
            "\n• {} — {}\n{}",
            line.headline,
            line.subject,
            base.join(&line.path)
        ));
    }
    if let Some(more) = fitted.more_line() {
        out.push('\n');
        out.push_str(&more);
    }
    out
}

/// Reads Telegram updates and confirms only the prefix the application has processed.
pub struct TelegramInbox {
    bot: Arc<Bot>,
    /// The first update not yet acknowledged by the application.
    offset: Mutex<i64>,
}

impl fmt::Debug for TelegramInbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TelegramInbox")
    }
}

/// The body of a `getUpdates` call: what follows the read position, at once, messages only.
#[derive(Serialize)]
struct GetUpdates {
    offset: i64,
    timeout: u32,
    allowed_updates: [&'static str; 1],
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u8>,
}

/// Telegram's answer to `getUpdates`.
#[derive(Deserialize)]
struct Updates {
    result: Vec<Update>,
}

#[derive(Deserialize)]
struct Update {
    update_id: i64,
    #[serde(default)]
    message: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Message {
    chat: Chat,
    #[serde(default)]
    text: Option<String>,
    /// When the chat sent it, in Unix seconds.
    #[serde(default)]
    date: Option<i64>,
    #[serde(default)]
    from: Option<User>,
    #[serde(default)]
    forward_origin: Option<serde_json::Value>,
    #[serde(default)]
    forward_date: Option<i64>,
    #[serde(default)]
    reply_to_message: Option<RepliedMessage>,
}

#[derive(Deserialize)]
struct User {
    id: i64,
    is_bot: bool,
}

impl User {
    /// The message `id` of this sender, when the sender is a bot.
    fn message(&self, id: i64) -> Option<BotMessage> {
        Some(BotMessage {
            bot: positive(self.id).filter(|_| self.is_bot)?,
            id: positive(id)?,
        })
    }
}

#[derive(Deserialize)]
struct RepliedMessage {
    message_id: i64,
    chat: Chat,
    from: Option<User>,
}

impl Message {
    fn replied_to_bot(&self) -> Option<BotMessage> {
        if self.chat.kind != "private"
            || self.chat.id <= 0
            || self.forward_origin.is_some()
            || self.forward_date.is_some()
        {
            return None;
        }
        self.from
            .as_ref()
            .filter(|sender| sender.id == self.chat.id && !sender.is_bot)?;
        let reply = self.reply_to_message.as_ref()?;
        if reply.chat.id != self.chat.id || reply.chat.kind != "private" {
            return None;
        }
        reply.from.as_ref()?.message(reply.message_id)
    }
}

#[derive(Deserialize)]
struct Chat {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
}

impl TelegramInbox {
    fn offset(&self) -> i64 {
        *self.offset.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read_past(&self, update_id: i64) {
        let mut offset = self.offset.lock().unwrap_or_else(PoisonError::into_inner);
        *offset = (*offset).max(update_id.saturating_add(1));
    }

    async fn get_updates(&self, limit: Option<u8>) -> Result<Answer, SendFailure> {
        self.bot
            .call(
                "getUpdates",
                &GetUpdates {
                    offset: self.offset(),
                    timeout: 0,
                    allowed_updates: ["message"],
                    limit,
                },
            )
            .await
    }
}

fn link_update(message: serde_json::Value) -> Option<LinkUpdate> {
    let message: Message = serde_json::from_value(message).ok()?;
    let reply_to = message.replied_to_bot();
    let text = message.text?;
    let sent_at = OffsetDateTime::from_unix_timestamp(message.date?).ok()?;
    let chat = ChannelAddress::parse(ChannelKind::Telegram, &message.chat.id.to_string()).ok()?;
    Some(LinkUpdate {
        chat,
        private: message.chat.kind == "private",
        reply_to,
        text,
        sent_at,
    })
}

#[async_trait]
impl LinkInbox for TelegramInbox {
    fn bot_name(&self) -> &str {
        &self.bot.name
    }

    async fn updates(&self) -> Result<Vec<InboxUpdate>, SendFailure> {
        let answer = self.get_updates(None).await?;
        let updates = serde_json::from_slice::<Updates>(&answer.body)
            .map_err(|_| permanent(FailureReason::Refused))?;
        let mut batch: Vec<_> = updates
            .result
            .into_iter()
            .map(|update| InboxUpdate {
                position: update.update_id,
                message: update.message.and_then(link_update),
            })
            .collect();
        batch.sort_unstable_by_key(|update| update.position);
        Ok(batch)
    }

    async fn acknowledge(&self, position: i64) -> Result<(), SendFailure> {
        self.read_past(position);
        // Telegram confirms only updates below the offset. Any update returned
        // by this request remains available to the next inbox read.
        self.get_updates(Some(1)).await.map(|_| ())
    }
}
