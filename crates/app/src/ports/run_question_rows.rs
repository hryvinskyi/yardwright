//! The rows the store keeps of the questions of runs that go to a member's outside channels.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{HoldId, MemberId, ProjectId};
use yw_domain::notify::ChannelKind;

use super::store::StoreResult;
use crate::records::{BotMessage, RunQuestionDelivery};

/// On which of their channels a member wants the questions of their runs, and how far the delivery of each
/// question is.
///
/// Both go with the channel they are for: with its removal, and when its address or its confirmation
/// becomes another one.
#[async_trait]
pub trait RunQuestionRows: Send {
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
}
