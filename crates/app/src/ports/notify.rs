//! The outside channels yw tells members through, and the inbox the server's bot reads the
//! messages that link a chat from.
//!
//! A [`ChannelSender`] sends one text to one address and answers how it failed, as a category it
//! chose itself: it never retries, since the next pass of the sender is the retry, and nothing it
//! answers carries a token, an address, a code or the channel's own words. The use cases pick a
//! sender from the [`ChannelRegistry`] by the kind of the member's channel.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::notify::{ChannelAddress, ChannelKind, NoticeText, SendFailureKind};

use crate::public_url::PublicUrl;
use crate::records::BotMessage;

/// What a channel is asked to send. The channel prints it in its own form and escapes what
/// members wrote as it requires.
#[derive(Clone, PartialEq, Eq)]
pub enum Outgoing {
    /// A notice of what waits for a member: each line's path is opened below `base`.
    Notice {
        /// The notice, before the channel fits it to its length limit and prints it.
        text: NoticeText,
        /// The server's public address, put in front of each line's path.
        base: PublicUrl,
    },
    /// A text yw wrote, sent as it is: a confirmation code, or the reply to a link.
    Plain(String),
}

impl fmt::Debug for Outgoing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Notice { text, base } => f
                .debug_struct("Notice")
                .field("text", text)
                .field("base", base)
                .finish(),
            Self::Plain(_) => f.write_str("Plain(***)"),
        }
    }
}

/// Why a channel did not take a text, as a short category the adapter chose. It carries no text
/// of the channel's, so it may be logged and stored as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendFailure {
    /// Whether the send may be tried again, is given up, or also breaks the member's channel.
    pub kind: SendFailureKind,
    /// The category of the failure.
    pub reason: FailureReason,
}

/// The categories a failed send is told by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailureReason {
    /// No answer came in time.
    Timeout,
    /// The mail server has the whole mail and did not say whether it takes it, so the mail may arrive.
    Unanswered,
    /// The connection was refused, or the channel refused the request for a reason of its own.
    Refused,
    /// The channel answered that too much was sent.
    Http429,
    /// The channel answered an error of its own.
    Http5xx,
    /// The channel answered that the request was wrong.
    Http4xx,
    /// The mail server answered that it may take the mail later.
    Smtp4xx,
    /// The mail server refused the mail.
    Smtp5xx,
    /// The channel answered that the address does not exist or refuses the server's bot.
    UnknownAddress,
    /// The channel refused the server's own credentials: a matter for the operator, not for the
    /// member whose channel it is.
    Credentials,
}

impl FailureReason {
    /// The category as a short, stable text: `timeout`, `unanswered`, `refused`, `http 429`, `http 5xx`,
    /// `http 4xx`, `smtp 4xx`, `smtp 5xx`, `unknown address` or `credentials`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Unanswered => "unanswered",
            Self::Refused => "refused",
            Self::Http429 => "http 429",
            Self::Http5xx => "http 5xx",
            Self::Http4xx => "http 4xx",
            Self::Smtp4xx => "smtp 4xx",
            Self::Smtp5xx => "smtp 5xx",
            Self::UnknownAddress => "unknown address",
            Self::Credentials => "credentials",
        }
    }

    /// Whether the operator of the server must act on it, because the server's own credentials
    /// were refused.
    pub const fn concerns_operator(self) -> bool {
        matches!(self, Self::Credentials)
    }
}

impl fmt::Display for FailureReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One kind of outside channel: sends a text to an address of its kind, once.
#[async_trait]
pub trait ChannelSender: Send + Sync {
    /// The kind of channel it sends on.
    fn kind(&self) -> ChannelKind;

    /// Sends `what` to `to`, once, within the adapter's own time limit, which stays below the
    /// limit a request to the server has.
    ///
    /// # Errors
    /// The [`SendFailure`] of a text the channel did not take.
    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure>;

    /// Sends a question and returns the message it became when the channel matches replies by it.
    ///
    /// # Errors
    /// The channel refused the send or the adapter could not verify its result.
    async fn send_question(
        &self,
        to: &ChannelAddress,
        what: &Outgoing,
    ) -> Result<Option<BotMessage>, SendFailure> {
        self.send(to, what).await?;
        Ok(None)
    }
}

/// A message the server's bot received in a chat, for linking or replying to a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkUpdate {
    /// The chat it came from, as an address yw can send to.
    pub chat: ChannelAddress,
    /// Whether the chat is one person's own chat with the bot. Only such a chat may become a
    /// member's channel, since everyone in a group would read what yw sends there.
    pub private: bool,
    /// The bot message the user directly replied to in their private chat.
    pub reply_to: Option<BotMessage>,
    /// What was written.
    pub text: String,
    /// When the chat sent it, by the channel's clock.
    pub sent_at: OffsetDateTime,
}

/// One update at an addressable point in the bot's inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxUpdate {
    /// The channel's inbox position, used when confirming a prefix of updates.
    pub position: i64,
    /// The message, if the channel supplied text from a usable chat.
    pub message: Option<LinkUpdate>,
}

/// Reads the bot's inbox without confirming messages that may still need to be saved.
#[async_trait]
pub trait LinkInbox: Send + Sync {
    /// The bot's name, which a member writes to.
    fn bot_name(&self) -> &str;

    /// Reads one batch, oldest first. Unconfirmed updates may be delivered again.
    ///
    /// # Errors
    /// The [`SendFailure`] of a read the channel did not answer.
    async fn updates(&self) -> Result<Vec<InboxUpdate>, SendFailure>;

    /// Confirms all updates through `position`. The caller has processed the whole prefix.
    ///
    /// # Errors
    /// The [`SendFailure`] when the channel did not confirm the acknowledgement.
    async fn acknowledge(&self, position: i64) -> Result<(), SendFailure>;
}

/// The channels the server can send on, one sender per kind.
#[derive(Clone, Default)]
pub struct ChannelRegistry {
    senders: BTreeMap<ChannelKind, Arc<dyn ChannelSender>>,
}

impl ChannelRegistry {
    /// The registry of these senders, each under its kind; of two senders of one kind, the later
    /// one is kept.
    pub fn new(senders: impl IntoIterator<Item = Arc<dyn ChannelSender>>) -> Self {
        Self {
            senders: senders
                .into_iter()
                .map(|sender| (sender.kind(), sender))
                .collect(),
        }
    }

    /// The sender of this kind; `None` when the server sends on no channel of it.
    pub fn get(&self, kind: ChannelKind) -> Option<&Arc<dyn ChannelSender>> {
        self.senders.get(&kind)
    }

    /// The kinds it sends on, ordered by kind.
    pub fn kinds(&self) -> impl Iterator<Item = ChannelKind> + '_ {
        self.senders.keys().copied()
    }

    /// Whether it sends on no channel at all.
    pub fn is_empty(&self) -> bool {
        self.senders.is_empty()
    }
}

impl fmt::Debug for ChannelRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.senders.keys()).finish()
    }
}
