//! The rows the store keeps of what wide claims announced to the holders of their areas.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::grant::GrantDecision;
use yw_domain::ids::{MessageId, ProjectId};
use yw_domain::wide::WideAsk;

use super::store::StoreResult;
use crate::records::WideAskRecord;

/// The announcements wide claims sent to the holders of their areas.
#[async_trait]
pub trait WideAskRows: Send {
    /// Stores an announcement, which yw has not acknowledged yet: one whose `acked_by_dibs` is set
    /// fails with [`StoreError::Backend`](super::StoreError::Backend). A second one for the same
    /// message fails with [`StoreError::Duplicate`](super::StoreError::Duplicate).
    async fn insert_wide_ask(&mut self, project: ProjectId, ask: &WideAsk) -> StoreResult<()>;
    /// The announcement the message carries, if it carries one.
    async fn wide_ask(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<Option<WideAsk>>;
    /// Every announcement that neither its holder nor yw on their behalf has acknowledged yet,
    /// ordered by message, including those yw left to their holders or settled: the holder may
    /// still acknowledge them.
    async fn open_wide_asks(&mut self, project: ProjectId) -> StoreResult<Vec<WideAsk>>;
    /// The announcements of [`WideAskRows::open_wide_asks`] that still wait for yw or their
    /// holder — not settled — ordered by message. One yw left to its holder is listed, since it
    /// waits for them; one yw settled is not, although its holder may still acknowledge it.
    async fn waiting_wide_asks(&mut self, project: ProjectId) -> StoreResult<Vec<WideAsk>>;
    /// The announcements of [`WideAskRows::open_wide_asks`] not settled yet, ordered by message,
    /// each with whether yw left it to its holder and when it was sent: the `created_at` of the
    /// message that carries it. yw judges on their holders' behalf those not left to them; one
    /// left to its holder is only settled once it closes.
    async fn open_wide_asks_with_time(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(WideAskRecord, OffsetDateTime)>>;
    /// Leaves the announcement the message carries to its holder for good: yw never acknowledges
    /// it on their behalf ([`WideAskRows::open_wide_asks_with_time`] marks it), and it stays open
    /// for the holder to acknowledge. Leaving one again changes nothing, and a message that carries
    /// none is left alone.
    async fn leave_wide_ask_to_holder(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<()>;
    /// Settles the announcement the message carries at `at`, because it closed: yw stops judging
    /// it ([`WideAskRows::open_wide_asks_with_time`] leaves it out) and never acknowledges it, and
    /// it stays open for the holder to acknowledge. One settled already keeps its first time, one
    /// yw acknowledged is not settled, and a message that carries none is left alone.
    async fn settle_wide_ask(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Records that yw acknowledged the announcement the message carries on its holder's behalf, at
    /// `at`, because of `because`. An announcement yw already acknowledged keeps its first
    /// acknowledgement, a settled one is not acknowledged, and a message that carries none is left
    /// alone. `because` is never [`GrantDecision::Holder`], which the store refuses as
    /// [`StoreError::Backend`](super::StoreError::Backend).
    async fn mark_wide_ask_acked_by_dibs(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
        because: GrantDecision,
    ) -> StoreResult<()>;
}
