//! Conversations, their messages, what was read of them, and escalations.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use yw_domain::claim::ClaimInstance;
use yw_domain::escalation::EscalationSubject;
use yw_domain::ids::{ItemId, MemberId, MessageId, ThreadId};
use yw_domain::message::{Author, Body, Importance, Recipients, SessionLabel, Subject};

/// A conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRecord {
    /// Its id.
    pub id: ThreadId,
    /// Its subject.
    pub subject: Subject,
    /// The work item it is about, if any.
    pub item: Option<ItemId>,
    /// Who started it: a member, or yw.
    pub author: Author,
    /// Whom it is addressed to.
    pub recipients: Recipients,
    /// When it started.
    pub created_at: OffsetDateTime,
}

/// The conversation yw keeps with the holder of one claim about that claim: at most one per
/// claim, and one claim per conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimThread {
    /// The conversation.
    pub thread: ThreadId,
    /// The claim it is about.
    pub claim: ClaimInstance,
    /// When yw last told the holder, in this conversation, that the base moved under the claim's
    /// work; `None` while it never did.
    pub base_moved_told_at: Option<OffsetDateTime>,
}

/// One message of a conversation. Messages never change once written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRecord {
    /// Its id.
    pub id: MessageId,
    /// The thread.
    pub thread: ThreadId,
    /// Who wrote it: a member, or yw.
    pub author: Author,
    /// The label of the session it was written from.
    pub label: SessionLabel,
    /// Its text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each of its recipients is asked to acknowledge it.
    pub ack_required: bool,
    /// When it was written.
    pub created_at: OffsetDateTime,
}

/// That a member read a message, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadMark {
    /// The reader.
    pub member: MemberId,
    /// When they read it.
    pub at: OffsetDateTime,
}

/// A thread with its message counts, as one reader sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSummary {
    /// The thread.
    pub thread: ThreadRecord,
    /// How many messages it has.
    pub messages: u64,
    /// How many of them the reader has not read and did not write: always `unread_from_people`
    /// and `unread_from_dibs` together.
    pub unread: u64,
    /// How many of the unread ones a member wrote.
    pub unread_from_people: u64,
    /// How many of the unread ones yw wrote. What yw wrote in a thread started in the
    /// reader's name is the reader's own, and so never unread.
    pub unread_from_dibs: u64,
    /// How many of its messages members wrote, read or not, the reader's own included.
    pub from_people: u64,
    /// How many of its messages yw wrote, read or not, in whoever's name.
    pub from_dibs: u64,
    /// The member who wrote its newest message from people, the reader included, when a member
    /// wrote one.
    pub last_from: Option<MemberId>,
    /// The member who wrote its newest unread message from people, when there is one.
    pub last_unread_from: Option<MemberId>,
    /// When its newest message was written.
    pub last_message_at: Option<OffsetDateTime>,
    /// The message stored in it last.
    pub last_message: Option<MessageId>,
    /// The highest importance among its messages, read or not.
    pub importance: Importance,
    /// The highest importance among the unread ones: normal when none is unread.
    pub unread_importance: Importance,
}

/// Whose messages a mark of reading covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrittenBy {
    /// Every message, whoever wrote it.
    Anyone,
    /// Only what yw wrote.
    Dibs,
}

impl WrittenBy {
    /// Whether only what yw wrote is covered.
    pub const fn dibs_only(self) -> bool {
        matches!(self, Self::Dibs)
    }
}

/// An escalation: the message that asked the arbiters, what it is about, and whom it asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscalationRecord {
    /// The message, written by yw, that asks for an acknowledgement.
    pub message: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// What it is about.
    pub subject: EscalationSubject,
    /// The member who escalated; for one yw raised on its own, the member it is recorded for,
    /// one of its parties, who asked nothing.
    pub by: MemberId,
    /// Whether yw raised it on its own, nobody having asked.
    pub raised_by_dibs: bool,
    /// The pairs of colliding claims the order rule ties that yw put to its arbiters, each by
    /// its two work items, the lower first. A pair is put to one escalation once.
    pub ties: BTreeSet<[ItemId; 2]>,
    /// The arbiters it reached; one of them acknowledging it settles it.
    pub arbiters: BTreeSet<MemberId>,
    /// When.
    pub created_at: OffsetDateTime,
}

/// When a conversation was last active, and the work item it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadActivity {
    /// The thread.
    pub thread: ThreadId,
    /// The work item it is about, if any.
    pub item: Option<ItemId>,
    /// When its newest message was written, or when it started if it has none.
    pub last_activity: OffsetDateTime,
}
