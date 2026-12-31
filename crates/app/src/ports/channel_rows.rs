//! The rows the store keeps of members' outside channels.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::notify::{ChannelKind, MailAddress};

use super::store::StoreResult;
use crate::records::{ChannelRecord, InProject};
use crate::token::TokenHash;

/// Where yw reaches members outside their sessions: at most one channel of each kind per member, from
/// the code that is to confirm it on.
///
/// A member's channels go with the member's removal through the use case.
#[async_trait]
pub trait ChannelRows: Send {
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
    /// changes it; only [`ChannelRows::delete_channels_of`] and [`ChannelRows::forget_code_drawn`]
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
}
