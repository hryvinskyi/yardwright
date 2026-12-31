//! Conversations: threads, their messages, who has read and acknowledged them, and what is still to
//! be delivered.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::{NamedMessage, NamedSummary, NamedThread};
use yw_app::use_cases::{
    Acknowledged, DeliverableMessage, NoSessionAtWork, RecipientAck, RecipientStatus,
    UnackedMessage, UnreadConversations,
};
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, MessageId, ThreadId};
use yw_domain::message::{Body, Importance, Recipients, SessionLabel, Subject};

/// A conversation.
#[derive(Debug, Serialize)]
pub struct ThreadView {
    /// Its id.
    pub id: ThreadId,
    /// Its subject.
    pub subject: Subject,
    /// The work item it is about.
    pub item: Option<ItemId>,
    /// Who started it: a member's handle, or `dibs`.
    pub author: String,
    /// Whether yw started it, in the project's name.
    pub system: bool,
    /// Whether it is addressed to every person in the project.
    pub to_project: bool,
    /// The members it is addressed to; empty when it is addressed to the project.
    pub to: Vec<Handle>,
    /// When it started.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
}

impl ThreadView {
    /// The view of a thread.
    pub fn of(named: NamedThread) -> Self {
        let thread = named.record;
        Self {
            id: thread.id,
            subject: thread.subject,
            item: thread.item,
            system: named.author.is_dibs(),
            author: named.author.to_string(),
            to_project: matches!(thread.recipients, Recipients::Project),
            to: named.recipients,
            created_at: thread.created_at,
        }
    }
}

/// A message.
#[derive(Debug, Serialize)]
pub struct MessageView {
    /// Its id.
    pub id: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// Who wrote it: a member's handle, or `dibs`.
    pub author: String,
    /// Whether yw wrote it, in the project's name: it counts toward no limit and is shown as
    /// from yw.
    pub system: bool,
    /// The label of the session it was written from.
    pub label: SessionLabel,
    /// Its text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge it.
    pub ack_required: bool,
    /// When it was written.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
    /// In a thread read, for a message that asks to be acknowledged: each recipient and when they
    /// acknowledged it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acks: Option<Vec<RecipientAckView>>,
}

impl MessageView {
    /// The view of a message.
    pub fn of(named: NamedMessage) -> Self {
        let message = named.record;
        Self {
            id: message.id,
            thread: message.thread,
            system: named.author.is_dibs(),
            author: named.author.to_string(),
            label: message.label,
            body: message.body,
            importance: message.importance,
            ack_required: message.ack_required,
            created_at: message.created_at,
            acks: None,
        }
    }

    /// The view of a message of a thread read, with its recipients' acknowledgements when it asks
    /// for them.
    pub fn in_thread(named: NamedMessage, acks: Option<Vec<RecipientAck>>) -> Self {
        Self {
            acks: acks.map(|acks| acks.into_iter().map(RecipientAckView::of).collect()),
            ..Self::of(named)
        }
    }
}

/// One recipient of a message that asks to be acknowledged.
#[derive(Debug, Serialize)]
pub struct RecipientAckView {
    /// The recipient.
    pub member: Handle,
    /// When they acknowledged it; `null` while they have not.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub acked_at: Option<OffsetDateTime>,
}

impl RecipientAckView {
    /// The view of one recipient's acknowledgement.
    pub fn of(ack: RecipientAck) -> Self {
        Self {
            member: ack.handle,
            acked_at: ack.acked_at,
        }
    }
}

/// An acknowledgement recorded.
#[derive(Debug, Serialize)]
pub struct AckView {
    /// The message.
    pub message: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// The recipient who acknowledged it.
    pub member: Handle,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
}

impl AckView {
    /// The view of an acknowledgement.
    pub fn of(acknowledged: Acknowledged) -> Self {
        Self {
            message: acknowledged.ack.message,
            thread: acknowledged.thread,
            member: acknowledged.member,
            at: acknowledged.ack.at,
        }
    }
}

/// One recipient of a message its author sent: when they read it and acknowledged it.
#[derive(Debug, Serialize)]
pub struct RecipientStatusView {
    /// The recipient.
    pub member: Handle,
    /// When they read it.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub read_at: Option<OffsetDateTime>,
    /// When they acknowledged it.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub acked_at: Option<OffsetDateTime>,
}

impl RecipientStatusView {
    /// The view of one recipient's standing.
    pub fn of(status: RecipientStatus) -> Self {
        Self {
            member: status.member,
            read_at: status.read_at,
            acked_at: status.acked_at,
        }
    }
}

/// A message awaiting the caller's acknowledgement, with its thread.
#[derive(Debug, Serialize)]
pub struct UnackedView {
    /// The thread.
    pub thread: ThreadView,
    /// The message.
    pub message: MessageView,
}

impl UnackedView {
    /// The view of an unacknowledged message.
    pub fn of(unacked: UnackedMessage) -> Self {
        Self {
            thread: ThreadView::of(unacked.thread),
            message: MessageView::of(unacked.message),
        }
    }
}

/// A message still to be delivered to the caller's agent, with its thread.
#[derive(Debug, Serialize)]
pub struct DeliverableView {
    /// The thread.
    pub thread: ThreadView,
    /// The message.
    pub message: MessageView,
    /// Whether it awaits the caller's acknowledgement.
    pub awaiting_ack: bool,
    /// Whether acknowledging it grants something, as a wide claim's announcement grants edits.
    pub ack_grants: bool,
}

impl DeliverableView {
    /// The view of a deliverable message.
    pub fn of(entry: DeliverableMessage) -> Self {
        Self {
            thread: ThreadView::of(entry.thread),
            message: MessageView::of(entry.message),
            awaiting_ack: entry.awaiting_ack,
            ack_grants: entry.ack_grants,
        }
    }
}

/// A conversation with its counts as the caller sees them.
#[derive(Debug, Serialize)]
pub struct ThreadSummaryView {
    /// The thread.
    pub thread: ThreadView,
    /// How many messages it has.
    pub messages: u64,
    /// How many of them the caller has not read and did not write: `unread_from_people` and
    /// `unread_from_dibs` together.
    pub unread: u64,
    /// How many of the unread ones a member wrote.
    pub unread_from_people: u64,
    /// How many of the unread ones yw wrote, in whoever's name the conversation was started.
    pub unread_from_dibs: u64,
    /// The member who wrote the newest unread message from people, when there is one.
    pub last_unread_from: Option<Handle>,
    /// When its newest message was written.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub last_message_at: Option<OffsetDateTime>,
    /// The highest importance among its messages.
    pub importance: Importance,
    /// How many of its messages ask the caller for an acknowledgement they have not given.
    pub awaiting_ack: u64,
}

impl ThreadSummaryView {
    /// The view of a summary.
    pub fn of(named: NamedSummary) -> Self {
        Self {
            thread: ThreadView::of(named.thread),
            messages: named.messages,
            unread: named.unread,
            unread_from_people: named.unread_from_people,
            unread_from_dibs: named.unread_from_dibs,
            last_unread_from: named.last_unread_from,
            last_message_at: named.last_message_at,
            importance: named.importance,
            awaiting_ack: named.awaiting_ack,
        }
    }
}

/// How many conversations have messages the caller has not read, by who wrote them; a
/// conversation with unread messages of both is counted in both.
#[derive(Debug, Serialize)]
pub struct UnreadConversationsView {
    /// The conversations with unread messages a member wrote.
    pub from_people: u64,
    /// The conversations with unread messages yw wrote.
    pub from_dibs: u64,
}

impl UnreadConversationsView {
    /// The view of the counts.
    pub fn of(counts: UnreadConversations) -> Self {
        Self {
            from_people: counts.from_people,
            from_dibs: counts.from_dibs,
        }
    }
}

/// A recipient of what the caller sent none of whose sessions was seen within the last hour: the
/// message waits for their next session.
#[derive(Debug, Serialize)]
pub struct NoSessionAtWorkView {
    /// The recipient's handle.
    pub member: Handle,
    /// Whether they hold a live claim, whose areas may be asked of them with a grant request.
    pub holds_live_claim: bool,
}

impl NoSessionAtWorkView {
    /// The views of the recipients, in the order given.
    pub fn all(recipients: Vec<NoSessionAtWork>) -> Vec<Self> {
        recipients
            .into_iter()
            .map(|recipient| Self {
                member: recipient.member,
                holds_live_claim: recipient.holds_live_claim,
            })
            .collect()
    }
}
