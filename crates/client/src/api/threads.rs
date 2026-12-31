//! The conversations and their messages: how one is started, answered, read and acknowledged, and what
//! waits for a member.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, MessageId, SessionId, ThreadId};
use yw_domain::message::{Body, Importance, SessionLabel, Subject};

use super::{Grant, GrantAsk, PendingOffer};

/// A conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// Its id.
    pub id: ThreadId,
    /// Its subject.
    pub subject: Subject,
    /// The work item it is about.
    pub item: Option<ItemId>,
    /// Who started it: a member's handle, or `dibs`.
    pub author: Handle,
    /// Whether yw started it, in the project's name.
    #[serde(default)]
    pub system: bool,
    /// Whether it is addressed to every person in the project.
    pub to_project: bool,
    /// The members it is addressed to.
    pub to: Vec<Handle>,
    /// When it started.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// A message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Its id.
    pub id: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// Who wrote it: a member's handle, or `dibs`.
    pub author: Handle,
    /// Whether yw wrote it, in the project's name.
    #[serde(default)]
    pub system: bool,
    /// The label of the session it was written from.
    pub label: SessionLabel,
    /// Its text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    #[serde(default)]
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge it.
    #[serde(default)]
    pub ack_required: bool,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// In a thread read, for a message that asks to be acknowledged: each recipient and when they
    /// acknowledged it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acks: Option<Vec<RecipientAck>>,
}

/// One recipient of a message that asks to be acknowledged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientAck {
    /// The recipient.
    pub member: Handle,
    /// When they acknowledged it; `None` while they have not.
    #[serde(with = "time::serde::rfc3339::option")]
    pub acked_at: Option<OffsetDateTime>,
}

/// Whom a new thread goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recipients {
    /// These members.
    Members(Vec<Handle>),
    /// Every person in the project.
    Project,
}

/// `POST /v1/threads`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartThread {
    /// The subject.
    pub subject: Subject,
    /// The recipients.
    pub to: Recipients,
    /// The work item it is about.
    pub item: Option<ItemId>,
    /// The label of the session it is written from.
    pub label: SessionLabel,
    /// The first message.
    pub body: Body,
    /// How much the first message asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge the first message.
    pub ack_required: bool,
}

/// The JSON body of [`StartThread`].
#[derive(Serialize)]
pub(crate) struct StartThreadBody<'a> {
    subject: &'a Subject,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<&'a [Handle]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    to_project: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<ItemId>,
    label: &'a SessionLabel,
    body: &'a Body,
    importance: Importance,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ack_required: bool,
}

impl<'a> StartThreadBody<'a> {
    pub(crate) fn of(start: &'a StartThread) -> Self {
        let (to, to_project) = match &start.to {
            Recipients::Members(handles) => (Some(handles.as_slice()), false),
            Recipients::Project => (None, true),
        };
        Self {
            subject: &start.subject,
            to,
            to_project,
            item: start.item,
            label: &start.label,
            body: &start.body,
            importance: start.importance,
            ack_required: start.ack_required,
        }
    }
}

/// `POST /v1/threads`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    /// The thread.
    pub thread: Thread,
    /// Its first message.
    pub message: Message,
    /// The members it names none of whose sessions was seen within the last hour: it waits for
    /// their next session. Empty from a server that does not say.
    #[serde(default)]
    pub no_session_at_work: Vec<NoSessionAtWork>,
}

/// A recipient of what the caller sent none of whose sessions was seen within the last hour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoSessionAtWork {
    /// The recipient.
    pub member: Handle,
    /// Whether they hold a live claim, whose areas may be asked of them with a grant request.
    pub holds_live_claim: bool,
}

/// `POST /v1/threads/{id}/messages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PostMessage {
    /// The label of the session it is written from.
    pub label: SessionLabel,
    /// The text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ack_required: bool,
}

/// `POST /v1/threads/{id}/messages`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posted {
    /// The message.
    pub message: Message,
    /// The members it reaches none of whose sessions was seen within the last hour: it waits for
    /// their next session. Empty from a server that does not say.
    #[serde(default)]
    pub no_session_at_work: Vec<NoSessionAtWork>,
}

/// A conversation with its counts as the caller sees them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSummary {
    /// The thread.
    pub thread: Thread,
    /// How many messages it has.
    pub messages: u64,
    /// How many the caller has not read and did not write.
    pub unread: u64,
    /// How many of the unread ones a member wrote; `None` from a server that does not split them.
    #[serde(default)]
    pub unread_from_people: Option<u64>,
    /// How many of the unread ones yw wrote; `None` from a server that does not split them.
    #[serde(default)]
    pub unread_from_dibs: Option<u64>,
    /// The member who wrote the newest unread message from people, when there is one and the
    /// server names them.
    #[serde(default)]
    pub last_unread_from: Option<Handle>,
    /// When its newest message was written.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_message_at: Option<OffsetDateTime>,
    /// The highest importance among its messages.
    #[serde(default)]
    pub importance: Importance,
    /// How many of its messages ask the caller for an acknowledgement they have not given.
    #[serde(default)]
    pub awaiting_ack: u64,
}

impl ThreadSummary {
    /// How many of its unread messages a member wrote. A server that does not split them counts
    /// every unread message here, so that nothing unread is hidden.
    pub fn unread_people(&self) -> u64 {
        self.unread_from_people.unwrap_or(self.unread)
    }

    /// How many of its unread messages yw wrote; none from a server that does not split them.
    pub fn unread_dibs(&self) -> u64 {
        self.unread_from_dibs.unwrap_or(0)
    }
}

/// `GET /v1/threads`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Threads {
    /// Newest activity first.
    pub threads: Vec<ThreadSummary>,
}

/// What `GET /v1/inbox` is asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct InboxRequest {
    /// Only the threads with unread messages.
    pub unread: bool,
    /// The messages awaiting the caller's acknowledgement too.
    pub unacked: bool,
    /// The messages still to be delivered to the caller's agent too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deliverable: bool,
}

/// A message still to be delivered to the caller's agent, with its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deliverable {
    /// The thread.
    pub thread: Thread,
    /// The message.
    pub message: Message,
    /// Whether it awaits the caller's acknowledgement.
    #[serde(default)]
    pub awaiting_ack: bool,
    /// Whether acknowledging it grants something, as a wide claim's announcement grants edits.
    #[serde(default)]
    pub ack_grants: bool,
}

/// A delivery claimed for one of the caller's sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryRecord {
    /// What: a message's id, or `offer:<slot>:<deadline>`.
    pub subject: String,
    /// The session that delivers it.
    pub session_id: SessionId,
    /// When it was claimed.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The answer of `POST /v1/messages/{id}/deliver` and `POST /v1/slots/{name}/offer/deliver`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivered {
    /// The delivery.
    pub delivery: DeliveryRecord,
}

/// A message awaiting the caller's acknowledgement, with its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unacked {
    /// The thread.
    pub thread: Thread,
    /// The message.
    pub message: Message,
}

/// `GET /v1/inbox`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    /// Newest activity first.
    pub threads: Vec<ThreadSummary>,
    /// The messages awaiting the caller's acknowledgement, newest first; empty unless asked for.
    #[serde(default)]
    pub unacked: Vec<Unacked>,
    /// The slots on offer to the caller.
    #[serde(default)]
    pub offers: Vec<PendingOffer>,
    /// The messages still to be delivered to the caller's agent, newest first; empty unless asked
    /// for.
    #[serde(default)]
    pub deliverable: Vec<Deliverable>,
    /// The grants asked of the caller that wait for their decision, newest first; empty from a
    /// server that does not list them.
    #[serde(default)]
    pub grant_asks: Vec<GrantAsk>,
    /// How many conversations the caller may read have unread messages from people and from
    /// yw; `None` from a server that does not count them.
    #[serde(default)]
    pub unread_conversations: Option<UnreadConversations>,
}

/// How many conversations have messages the caller has not read, by who wrote them; a
/// conversation with unread messages of both is counted in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadConversations {
    /// The conversations with unread messages a member wrote.
    pub from_people: u64,
    /// The conversations with unread messages yw wrote.
    pub from_dibs: u64,
}

impl Inbox {
    /// How many conversations have unread messages from people and from yw: the server's
    /// counts, or, from a server that does not count them, the threads of the answer counted by
    /// [`ThreadSummary::unread_people`] and [`ThreadSummary::unread_dibs`].
    pub fn unread(&self) -> UnreadConversations {
        self.unread_conversations.unwrap_or_else(|| {
            let count = |of: fn(&ThreadSummary) -> u64| {
                let counted = self
                    .threads
                    .iter()
                    .filter(|summary| of(summary) > 0)
                    .count();
                u64::try_from(counted).unwrap_or(u64::MAX)
            };
            UnreadConversations {
                from_people: count(ThreadSummary::unread_people),
                from_dibs: count(ThreadSummary::unread_dibs),
            }
        })
    }
}

/// An acknowledgement recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AckRecord {
    /// The message.
    pub message: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// The recipient who acknowledged it.
    pub member: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// `POST /v1/messages/{id}/ack`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acked {
    /// The acknowledgement that stands: the new one, or the caller's first.
    pub ack: AckRecord,
    /// `false` when the caller had acknowledged the message before.
    pub created: bool,
    /// The grants it made: for a wide claim's announcement, one per area it asked about that the
    /// caller still holds.
    #[serde(default)]
    pub granted: Vec<Grant>,
    /// Whether the message announced a wide claim that has ended, so the acknowledgement granted
    /// nothing.
    #[serde(default)]
    pub announcement_ended: bool,
}

/// One recipient of a message the caller sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientStatus {
    /// The recipient.
    pub member: Handle,
    /// When they read it.
    #[serde(with = "time::serde::rfc3339::option")]
    pub read_at: Option<OffsetDateTime>,
    /// When they acknowledged it.
    #[serde(with = "time::serde::rfc3339::option")]
    pub acked_at: Option<OffsetDateTime>,
}

/// `GET /v1/messages/{id}/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageStatus {
    /// The thread.
    pub thread: Thread,
    /// The message.
    pub message: Message,
    /// Its recipients, ordered by handle.
    pub recipients: Vec<RecipientStatus>,
}

/// `GET /v1/threads/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadDetail {
    /// The thread.
    pub thread: Thread,
    /// Its messages, oldest first.
    pub messages: Vec<Message>,
}

/// `POST /v1/threads/{id}/read`'s and `POST /v1/threads/read`'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkedRead {
    /// How many messages were unread before.
    pub newly_read: u64,
}

/// Which messages `POST /v1/threads/read` marks read together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadTogether {
    /// Every message yw wrote that the caller may read.
    FromDibs,
    /// Every message of every conversation filed under this work item that the caller may read.
    Item(ItemId),
}

/// The JSON body of [`ReadTogether`].
#[derive(Serialize)]
pub(crate) struct ReadTogetherBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<ItemId>,
}

impl ReadTogetherBody {
    /// The body naming `which`.
    pub(crate) const fn of(which: ReadTogether) -> Self {
        match which {
            ReadTogether::FromDibs => Self {
                from: Some("dibs"),
                item: None,
            },
            ReadTogether::Item(item) => Self {
                from: None,
                item: Some(item),
            },
        }
    }
}

/// `DELETE /v1/admin/threads/{id}`'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadDeleted {
    /// The conversation.
    pub thread_id: ThreadId,
    /// How many messages went with it.
    pub messages: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_send_answer_from_a_server_that_names_nobody_without_a_session_lists_nobody() {
        let message = json!({
            "id": 41, "thread": 31, "author": "alice", "label": "web", "body": "Hello",
            "created_at": "2026-03-02T09:00:00Z",
        });
        let posted: Posted = serde_json::from_value(json!({"message": message})).unwrap();
        assert!(posted.no_session_at_work.is_empty());
        let named: Posted = serde_json::from_value(json!({
            "message": message,
            "no_session_at_work": [{"member": "bob", "holds_live_claim": true}],
        }))
        .unwrap();
        assert_eq!(
            named.no_session_at_work,
            [NoSessionAtWork {
                member: "bob".parse().unwrap(),
                holds_live_claim: true,
            }]
        );
    }

    #[test]
    fn a_thread_goes_either_to_members_or_to_the_project() {
        let start = StartThread {
            subject: Subject::parse("hello").unwrap(),
            to: Recipients::Members(vec![Handle::parse("bob").unwrap()]),
            item: None,
            label: SessionLabel::parse("laptop/cli").unwrap(),
            body: Body::parse("hi").unwrap(),
            importance: Importance::Normal,
            ack_required: false,
        };
        assert_eq!(
            serde_json::to_value(StartThreadBody::of(&start)).unwrap(),
            json!({"subject": "hello", "to": ["bob"], "label": "laptop/cli", "body": "hi",
                   "importance": "normal"})
        );
        let project = StartThread {
            to: Recipients::Project,
            item: Some(ItemId(3)),
            importance: Importance::Urgent,
            ack_required: true,
            ..start
        };
        assert_eq!(
            serde_json::to_value(StartThreadBody::of(&project)).unwrap(),
            json!({"subject": "hello", "to_project": true, "item": 3, "label": "laptop/cli",
                   "body": "hi", "importance": "urgent", "ack_required": true})
        );
    }
}
