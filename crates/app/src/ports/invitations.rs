//! The rows the store keeps of invitations into a project.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{InvitationId, MemberId, ProjectId};
use yw_domain::invitation::{Invitation, InvitationEnd};

use super::store::StoreResult;
use crate::records::InProject;
use crate::token::TokenHash;

/// Invitations. Their addresses are kept no longer than somebody can join with them.
#[async_trait]
pub trait InvitationRows: Send {
    /// Stores a new invitation, which `secret` lets somebody join with.
    async fn insert_invitation(
        &mut self,
        project: ProjectId,
        invitation: &Invitation,
        secret: &TokenHash,
    ) -> StoreResult<()>;
    /// The invitation of this secret, in whichever project it is, open or not.
    async fn invitation_by_secret(
        &mut self,
        secret: &TokenHash,
    ) -> StoreResult<Option<InProject<Invitation>>>;
    /// The invitation of this id.
    async fn invitation(
        &mut self,
        project: ProjectId,
        id: InvitationId,
    ) -> StoreResult<Option<Invitation>>;
    /// Every invitation on record, those no longer open included, newest first.
    async fn invitations(&mut self, project: ProjectId) -> StoreResult<Vec<Invitation>>;
    /// Ends the invitation and erases its address; one that ended before keeps its first end.
    async fn end_invitation(
        &mut self,
        project: ProjectId,
        id: InvitationId,
        end: &InvitationEnd,
    ) -> StoreResult<()>;
    /// Withdraws every invitation the member made that is open at `at`, and erases their addresses;
    /// answers how many.
    async fn withdraw_invitations_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<u64>;
    /// How many are open.
    async fn open_invitations(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<usize>;
    /// How many were sent by mail at `since` or later, open or not.
    async fn mailed_invitations_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<usize>;
    /// Erases the address of each invitation whose time ran out, and removes those that have been closed
    /// ([`Invitation::closed_at`]) for [`Invitation::KEPT`]; answers how many it removed.
    async fn clear_old_invitations(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<u64>;
}
