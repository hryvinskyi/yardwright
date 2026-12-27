//! The rows the store keeps of members' sessions and of the checkouts they work in.

use async_trait::async_trait;
use std::collections::BTreeSet;

use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId, SessionId};
use yw_domain::message::SessionLabel;
use yw_domain::session::SessionCheckout;

use super::store::StoreResult;
use crate::records::SessionRecord;

/// Sessions of members.
#[async_trait]
pub trait SessionRows: Send {
    /// The session of this id.
    async fn session(
        &mut self,
        project: ProjectId,
        id: SessionId,
    ) -> StoreResult<Option<SessionRecord>>;
    /// The member's session of this label.
    async fn session_by_label(
        &mut self,
        project: ProjectId,
        member: MemberId,
        label: &SessionLabel,
    ) -> StoreResult<Option<SessionRecord>>;
    /// Stores the session, replacing the one of the same id.
    async fn save_session(
        &mut self,
        project: ProjectId,
        session: &SessionRecord,
    ) -> StoreResult<()>;
    /// Stores that a session reported working in a checkout: one record per session and checkout,
    /// whose member and time this one replaces.
    async fn save_session_checkout(
        &mut self,
        project: ProjectId,
        checkout: &SessionCheckout,
    ) -> StoreResult<()>;
    /// The checkouts the member's sessions reported at `since` or later, ordered by checkout and
    /// session.
    async fn session_checkouts(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<SessionCheckout>>;
    /// The members of the project with an open session registered or seen at `since` or later; a
    /// session ended since is left out.
    async fn members_seen_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<BTreeSet<MemberId>>;
    /// Forgets every checkout the session reported.
    async fn forget_session_checkouts(
        &mut self,
        project: ProjectId,
        session: SessionId,
    ) -> StoreResult<()>;
    /// Forgets every checkout of the project last reported before `before`; answers how many.
    async fn delete_session_checkouts_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64>;
}
