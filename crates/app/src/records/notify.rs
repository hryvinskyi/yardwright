//! Members' notification channels, and what is sent on them.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use yw_domain::ids::{BatchId, HoldId, MemberId, NotificationId, ProjectId, ThreadId};
use yw_domain::notify::{ChannelAddress, ChannelKind, NotifySubject};

use super::{MessageRecord, ThreadRecord};
use crate::token::TokenHash;

/// A member's channel of one kind, which they confirm with a code before yw tells them anything
/// there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelRecord {
    /// Whose channel it is.
    pub member: MemberId,
    /// Its kind; a member has at most one channel of each kind.
    pub kind: ChannelKind,
    /// Where it stands, with the address it has in that state.
    pub state: ChannelState,
    /// When its current code was drawn.
    pub created_at: OffsetDateTime,
}

/// Where a member's channel stands. A confirmed or broken channel always has its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelState {
    /// Waiting for the member to give back its code.
    Pending {
        /// Where the code was sent: a Slack member or an email address. `None` for a Telegram
        /// link, whose chat is learned from the message that carries the code.
        address: Option<ChannelAddress>,
        /// The hash of the code; the code itself is never stored.
        code: TokenHash,
        /// When the code stops being valid.
        expires_at: OffsetDateTime,
        /// How many wrong codes were entered for it.
        tries_used: u32,
    },
    /// Confirmed: yw tells the member through it.
    Confirmed {
        /// The confirmed address.
        address: ChannelAddress,
        /// When it was confirmed.
        at: OffsetDateTime,
        /// Whether the member lets a link sent there sign a browser in as them; for a mail address
        /// alone.
        signs_in: bool,
    },
    /// The channel answered that the address is gone: nothing more goes there until the member
    /// sets it again.
    Broken {
        /// The address that was confirmed.
        address: ChannelAddress,
        /// When it broke.
        at: OffsetDateTime,
        /// Why, as a short category yw wrote, never the channel's own text.
        reason: String,
    },
}

/// A message one of the server's bots sent. A chat counts its messages apart for each bot, so the
/// number alone names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BotMessage {
    /// The bot that sent it, by the channel's own id.
    pub bot: u64,
    /// The message, in the bot's chat with the member.
    pub id: u64,
}

/// Delivery progress for one active run question on a confirmed member channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunQuestionDelivery {
    /// The member who owns the question and its channel.
    pub member: MemberId,
    /// The active hold for the question.
    pub hold: HoldId,
    /// The channel onto which it is sent.
    pub kind: ChannelKind,
    /// Identifies the confirmed link used for the send.
    pub confirmed_at: OffsetDateTime,
    /// The number of attempts reserved for sending.
    pub attempts: u32,
    /// When another attempt is due, or when the delivery succeeded if sent.
    pub next_try: OffsetDateTime,
    /// Whether the notification was accepted by the channel.
    pub sent: bool,
    /// The outgoing message a Telegram reply must reference.
    pub message: Option<BotMessage>,
}

impl RunQuestionDelivery {
    /// Whether a channel can receive run question notifications.
    pub const fn supports(kind: ChannelKind) -> bool {
        matches!(kind, ChannelKind::Email | ChannelKind::Telegram)
    }
}

/// A raised message a member may be told about, with what decides it that no other read gives
/// cheaply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaisedMessage {
    /// The message.
    pub message: MessageRecord,
    /// Its conversation.
    pub thread: ThreadRecord,
    /// Whether it carries a request for a grant, settled or not.
    pub asks_grant: bool,
    /// The arbiters of the escalation whose message it is, settled or open; `None` when it is the
    /// message of no escalation.
    pub escalation_arbiters: Option<BTreeSet<MemberId>>,
}

/// One thing a member is told about outside their sessions: at most one per member and subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRecord {
    /// Its id.
    pub id: NotificationId,
    /// Whom it tells.
    pub member: MemberId,
    /// What it tells about.
    pub subject: NotifySubject,
    /// The conversation of what it tells about; it goes with that conversation.
    pub thread: ThreadId,
    /// When it was made.
    pub created_at: OffsetDateTime,
    /// Where it stands.
    pub state: NotificationState,
}

/// Where a notification stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationState {
    /// Still to be sent on some channel.
    Pending,
    /// No longer to be sent: what it tells about was seen or settled first.
    Withdrawn {
        /// When.
        at: OffsetDateTime,
    },
    /// Every channel's send is over, sent or given up.
    Done {
        /// When.
        at: OffsetDateTime,
    },
}

/// The sending of one notification on one kind of channel: at most one per notification and kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRecord {
    /// The notification it sends.
    pub notification: NotificationId,
    /// The kind of the member's channel it goes to.
    pub kind: ChannelKind,
    /// Where it stands.
    pub state: SendState,
    /// How many times it was tried.
    pub attempts: u32,
    /// When it may be tried next.
    pub next_attempt_at: OffsetDateTime,
}

/// Where a send stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendState {
    /// Still to be sent.
    Pending,
    /// Sent, as part of one message to the channel.
    Sent {
        /// When.
        at: OffsetDateTime,
        /// The message it went out in.
        batch: BatchId,
    },
    /// Given up.
    Failed {
        /// When.
        at: OffsetDateTime,
        /// Why, as a short category yw wrote (`timeout`, `http 503`, `refused address`), never
        /// the channel's own text.
        reason: String,
    },
}

/// The sends due for one member on one kind of channel in one project, which go out together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SendGroup {
    /// The project.
    pub project: ProjectId,
    /// The member.
    pub member: MemberId,
    /// The kind of channel.
    pub kind: ChannelKind,
}

/// A send that is due, with the notification it sends and that notification's conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueSend {
    /// The send.
    pub send: SendRecord,
    /// Its notification.
    pub notification: NotificationRecord,
    /// The notification's conversation.
    pub thread: ThreadRecord,
}
