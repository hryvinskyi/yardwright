//! The rows the store keeps of conversations: their messages, who read and acknowledged them, the
//! claims they are about, and the raised messages that count toward a limit.

use async_trait::async_trait;
use std::collections::BTreeSet;

use time::OffsetDateTime;

use yw_domain::claim::ClaimInstance;
use yw_domain::ids::{ItemId, MemberId, MessageId, ProjectId, ThreadId};
use yw_domain::message::Ack;

use super::store::StoreResult;
use crate::records::{
    ClaimThread, MessageRecord, ReadMark, SourceKey, ThreadActivity, ThreadRecord, ThreadSummary,
    WrittenBy,
};

/// Threads, their messages, and what each member has read.
#[async_trait]
pub trait ThreadRows: Send {
    /// Stores a new thread.
    async fn insert_thread(&mut self, project: ProjectId, thread: &ThreadRecord)
    -> StoreResult<()>;
    /// The thread of this id.
    async fn thread(
        &mut self,
        project: ProjectId,
        id: ThreadId,
    ) -> StoreResult<Option<ThreadRecord>>;
    /// The thread stored under a source key.
    async fn thread_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<ThreadRecord>>;
    /// Gives a stored thread its source key;
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when another thread of the project
    /// has it.
    async fn set_thread_source_key(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// Stores a new message.
    async fn insert_message(
        &mut self,
        project: ProjectId,
        message: &MessageRecord,
    ) -> StoreResult<()>;
    /// The message stored under a source key.
    async fn message_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<MessageRecord>>;
    /// Gives a stored message its source key;
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when another message of the project
    /// has it.
    async fn set_message_source_key(
        &mut self,
        project: ProjectId,
        message: MessageId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// The message of this id.
    async fn message(
        &mut self,
        project: ProjectId,
        id: MessageId,
    ) -> StoreResult<Option<MessageRecord>>;
    /// The thread's messages, oldest first.
    async fn messages(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
    ) -> StoreResult<Vec<MessageRecord>>;
    /// Every thread of the project — about `item` only, when given — with its counts as `reader`
    /// sees them, newest activity first. Whether the reader may read each thread is decided by the
    /// caller.
    async fn thread_summaries(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        item: Option<ItemId>,
    ) -> StoreResult<Vec<ThreadSummary>>;
    /// Every thread whose newest message, or whose start when it has none, is older than
    /// `before`, ordered by id.
    async fn quiet_threads(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<Vec<ThreadActivity>>;
    /// Removes a thread with its recipients, its messages, the claim it is the conversation of
    /// ([`ClaimThreadRows`]) and the notifications of what it holds with all their sends
    /// ([`NotifyRows`](super::NotifyRows)), and with each message what refers to it: read marks,
    /// acknowledgements, a wide claim's announcement, a request for a grant, the record that it
    /// counted toward its author's limit, its deliveries and its escalation. Answers how many
    /// messages went; a thread that does not exist removes nothing.
    async fn delete_thread(&mut self, project: ProjectId, thread: ThreadId) -> StoreResult<u64>;
    /// Records every message of the thread that does not speak for `reader` as read by them;
    /// answers how many were not before. A member's own messages, and what yw wrote on their
    /// behalf, are never unread, so they are never counted.
    async fn mark_read(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        thread: ThreadId,
        at: OffsetDateTime,
    ) -> StoreResult<u64>;
    /// Records as read by `reader`, in one statement, every message of these threads that does not
    /// speak for them, that `written_by` covers and that was stored no later than `through`, when
    /// one is given; answers how many were not read before. Which threads the reader may read is
    /// decided by the caller; an id of no thread marks nothing.
    async fn mark_read_in(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        threads: &BTreeSet<ThreadId>,
        written_by: WrittenBy,
        through: Option<MessageId>,
        at: OffsetDateTime,
    ) -> StoreResult<u64>;
}

/// Which conversation yw keeps with each claim's holder about that claim. The link names the
/// claim by its item, member and start, so it outlives the claim it names (an ending or a take-over
/// removes the claim first), and it goes with its conversation ([`ThreadRows::delete_thread`]).
#[async_trait]
pub trait ClaimThreadRows: Send {
    /// The conversation of the claim, with when a moved base was last told in it, if yw started
    /// one and it still exists.
    async fn claim_thread(
        &mut self,
        project: ProjectId,
        claim: &ClaimInstance,
    ) -> StoreResult<Option<ClaimThread>>;
    /// Stores a link. A second link for the same claim, or for the same conversation, fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn insert_claim_thread(
        &mut self,
        project: ProjectId,
        link: &ClaimThread,
    ) -> StoreResult<()>;
    /// Records that a moved base was told in the conversation at `at`, in place of any earlier
    /// time; a conversation no claim is linked to is left alone.
    async fn set_base_moved_told_at(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
}

/// The acknowledgements recipients recorded for messages, and when each member read them.
#[async_trait]
pub trait AckRows: Send {
    /// Stores an acknowledgement. A second one by the same member for the same message fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn insert_ack(&mut self, project: ProjectId, ack: &Ack) -> StoreResult<()>;
    /// The acknowledgements of a message, oldest first.
    async fn acks(&mut self, project: ProjectId, message: MessageId) -> StoreResult<Vec<Ack>>;
    /// The acknowledgements of every message of a thread, oldest first.
    async fn thread_acks(&mut self, project: ProjectId, thread: ThreadId) -> StoreResult<Vec<Ack>>;
    /// Every message that asks to be acknowledged, that does not speak for `member` and that
    /// `member` has not acknowledged, newest first. Whether the member is one of its recipients is
    /// decided by the caller.
    async fn ack_requests(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<MessageRecord>>;
    /// Who read a message and when, ordered by member.
    async fn reads_of(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<Vec<ReadMark>>;
}

/// The high and urgent messages members wrote themselves, which the project limits per hour.
#[async_trait]
pub trait RaisedRows: Send {
    /// Records that `member` wrote `message`, counted toward their limit, at `at`. A message is
    /// recorded once; a second record of it fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn insert_raised(
        &mut self,
        project: ProjectId,
        member: MemberId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// When the member's counted messages written at or after `since` were written, oldest
    /// first.
    async fn raised_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<OffsetDateTime>>;
}
