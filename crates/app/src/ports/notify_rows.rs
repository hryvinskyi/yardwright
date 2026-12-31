//! The rows the store keeps of members' outside channels and of what is sent on them.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{HoldId, MemberId, NotificationId, ProjectId};
use yw_domain::notify::{ChannelKind, MailAddress, NotifySubject};

use super::store::StoreResult;
use crate::records::{
    BotMessage, ChannelRecord, DueSend, InProject, NotificationRecord, NotificationState,
    RaisedMessage, RunQuestionDelivery, SendGroup, SendRecord,
};
use crate::token::TokenHash;

/// What yw tells members outside their sessions: their channels, the notifications it made for
/// them, and the sends of each notification on each channel, with the reads that decide what is
/// told and what is sent.
///
/// A notification is unique per member and subject, and a send per notification and kind, so
/// recording either twice changes nothing. A notification that leaves
/// [`NotificationState::Pending`] takes its pending sends with it. A member's channels, the
/// notifications and their sends go with their member's removal through the use case, and with
/// their conversation through [`ThreadRows::delete_thread`](super::ThreadRows::delete_thread).
#[async_trait]
pub trait NotifyRows: Send {
    /// The project's messages of high or urgent importance written at or after `from` and before
    /// `to`, oldest first (by time, then by id), each with its conversation, whether a request
    /// for a grant was made by it (settled or not), and the arbiters of the escalation whose
    /// message it is (settled or open). Whom each one reaches is the caller's to decide. The cost
    /// follows how many raised messages the window holds, not how many messages there are.
    async fn raised_messages(
        &mut self,
        project: ProjectId,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> StoreResult<Vec<RaisedMessage>>;

    /// Every project in which a member has a confirmed channel, ordered by id, leaving out those
    /// that moved to another server.
    async fn notify_projects(&mut self) -> StoreResult<Vec<ProjectId>>;

    /// Stores the member's channel of its kind, replacing the one they had. A pending channel
    /// whose code hash another pending channel of any project has fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn put_channel(&mut self, project: ProjectId, channel: &ChannelRecord)
    -> StoreResult<()>;

    /// The member's channels, in whatever state, ordered by the kind's key.
    async fn channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<ChannelRecord>>;

    /// The mail channels of every project whose member lets a link sent to this mailbox sign them in,
    /// whatever the case of its letters, ordered by project and member. A project that moved to another
    /// server is left out; one that waits for its deletion is not.
    async fn channels_signing_in(
        &mut self,
        mailbox: &MailAddress,
    ) -> StoreResult<Vec<InProject<ChannelRecord>>>;

    /// Removes the member's channel of this kind; answers whether there was one.
    async fn delete_channel(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool>;

    /// Removes every channel of the member, and when yw last drew a code for each kind of theirs;
    /// answers how many channels.
    async fn delete_channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<u64>;

    /// When yw last drew a code for the member's channel of this kind, if it ever did. The
    /// moment is kept apart from the channel: nothing done to the channel, its removal included,
    /// changes it; only [`NotifyRows::delete_channels_of`] and [`NotifyRows::forget_code_drawn`]
    /// remove it.
    async fn code_drawn_at(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<Option<OffsetDateTime>>;

    /// Records that yw drew a code for the member's channel of this kind at `at`, in place of
    /// the moment before.
    async fn record_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        at: OffsetDateTime,
    ) -> StoreResult<()>;

    /// Removes when yw last drew a code for the member's channel of this kind; answers whether
    /// that was recorded.
    async fn forget_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool>;

    /// Every member of the project with a confirmed channel, with when the earliest of their
    /// confirmed channels was confirmed, ordered by member. A pending or a broken channel does
    /// not count.
    async fn members_confirmed_since(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, OffsetDateTime)>>;

    /// The pending Telegram link whose code has this hash, in whichever project it is, expired or
    /// not: whether its code is still valid is the caller's to decide. A pending channel of
    /// another kind is never found here, nor is a link of a project that moved to another server.
    async fn pending_link_by_code_any_project(
        &mut self,
        code: &TokenHash,
    ) -> StoreResult<Option<InProject<ChannelRecord>>>;

    /// Whether a pending Telegram link of any project has a code still valid at `now`: one that
    /// expires after it. The links of a project that moved to another server do not count.
    async fn unexpired_link_pending_any_project(
        &mut self,
        now: OffsetDateTime,
    ) -> StoreResult<bool>;

    /// Removes the project's pending channels, of every kind, whose code is no longer valid at
    /// `now`: it expired at or before it. Answers how many went.
    async fn delete_expired_pending_channels(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<u64>;

    /// The project's enabled run question channels, by member and kind's key.
    async fn run_question_opt_ins(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, ChannelKind)>>;

    /// Changes a member's opt-in for a confirmed email or Telegram channel. Turning it off
    /// removes unfinished deliveries and reply links. Answers whether the setting changed.
    async fn set_run_question_opt_in(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        enabled: bool,
    ) -> StoreResult<bool>;

    /// Delivery progress for this member and active question hold on this channel.
    async fn run_question_delivery(
        &mut self,
        project: ProjectId,
        member: MemberId,
        hold: HoldId,
        kind: ChannelKind,
    ) -> StoreResult<Option<RunQuestionDelivery>>;

    /// Saves an attempt for an opted-in confirmed link and an active hold set by its member.
    /// The confirmation stamp must still match. A sent row and a newer attempt remain unchanged.
    /// An exact replay changes nothing. Answers whether the stored record changed.
    async fn put_run_question_delivery(
        &mut self,
        project: ProjectId,
        record: &RunQuestionDelivery,
    ) -> StoreResult<bool>;

    /// The active question a Telegram reply can address on this member's confirmed link.
    async fn run_question_telegram_reply(
        &mut self,
        project: ProjectId,
        member: MemberId,
        confirmed_at: OffsetDateTime,
        message: BotMessage,
    ) -> StoreResult<Option<RunQuestionDelivery>>;

    /// Whether any project's active question has a Telegram message awaiting replies. A
    /// project that moved to another server does not count.
    async fn run_question_telegram_pending_any_project(&mut self) -> StoreResult<bool>;

    /// Stores a notification; answers whether it is new. When the member already has one of the
    /// same subject, whatever its state, nothing changes and the answer is `false`. One whose id
    /// another notification of the project has fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn insert_notification(
        &mut self,
        project: ProjectId,
        notification: &NotificationRecord,
    ) -> StoreResult<bool>;

    /// The notification of this id.
    async fn notification(
        &mut self,
        project: ProjectId,
        id: NotificationId,
    ) -> StoreResult<Option<NotificationRecord>>;

    /// Whether the member has a notification of this subject, whatever its state.
    async fn has_notification(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subject: NotifySubject,
    ) -> StoreResult<bool>;

    /// The project's pending notifications, oldest first (by creation, then by id).
    async fn pending_notifications(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<NotificationRecord>>;

    /// Replaces the notification's state; answers whether it exists. A state other than
    /// [`NotificationState::Pending`] removes, in the same call, every send of it still pending,
    /// and keeps the sent and failed ones.
    async fn set_notification_state(
        &mut self,
        project: ProjectId,
        id: NotificationId,
        state: NotificationState,
    ) -> StoreResult<bool>;

    /// Removes the project's notifications withdrawn or done before `before`, with all their
    /// sends; a pending one is never removed here. Answers how many notifications went.
    async fn delete_settled_notifications_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64>;

    /// Stores a send; answers whether it is new. When the notification already has a send of the
    /// same kind, nothing changes and the answer is `false`.
    async fn insert_send(&mut self, project: ProjectId, send: &SendRecord) -> StoreResult<bool>;

    /// The sends of a notification, in whatever state, ordered by the kind's key.
    async fn sends_of(
        &mut self,
        project: ProjectId,
        notification: NotificationId,
    ) -> StoreResult<Vec<SendRecord>>;

    /// Up to `limit` groups, of every project, each with a pending send of a pending notification
    /// due at `now` (its next attempt at or before it): oldest due first, by the earliest next
    /// attempt among the group's due sends, then by project, member and the kind's key. The bound
    /// counts groups, so a group is never cut in two ([`NotifyRows::due_sends_of`] reads it whole).
    /// A project that moved to another server has no group here and takes none of the bound.
    async fn due_send_groups_any_project(
        &mut self,
        now: OffsetDateTime,
        limit: usize,
    ) -> StoreResult<Vec<SendGroup>>;

    /// Every pending send of a pending notification of the member, on this kind of channel, due
    /// at `now`, each with its notification and that notification's conversation; oldest due
    /// first (by next attempt, then by notification).
    async fn due_sends_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        now: OffsetDateTime,
    ) -> StoreResult<Vec<DueSend>>;

    /// Replaces the state, the attempts and the next attempt of the send of this notification and
    /// kind; answers whether it exists. A send that no longer exists is not stored again.
    async fn update_send(&mut self, project: ProjectId, send: &SendRecord) -> StoreResult<bool>;

    /// Removes the send of this notification and kind, if there is one.
    async fn delete_send(
        &mut self,
        project: ProjectId,
        notification: NotificationId,
        kind: ChannelKind,
    ) -> StoreResult<()>;

    /// When each message sent to the member's channel of this kind at or after `since` was sent:
    /// one time per batch, oldest first.
    async fn sent_batches_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<OffsetDateTime>>;

    /// Removes every pending send to the member's channel of this kind, keeping the sent and
    /// failed ones; answers how many went.
    async fn delete_pending_sends_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<u64>;
}
