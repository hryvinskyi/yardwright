//! The rows the store keeps of members, and of the tokens and browser sessions they sign in with.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::{ExternalLogin, PersonRole};

use super::store::StoreResult;
use crate::records::{InProject, MemberRecord, TokenRecord, UiSessionRecord};
use crate::token::{TokenHash, TokenPrefix};

/// Members.
#[async_trait]
pub trait MemberRows: Send {
    /// Stores a new member.
    async fn insert_member(&mut self, project: ProjectId, member: &MemberRecord)
    -> StoreResult<()>;
    /// The member of this id.
    async fn member(
        &mut self,
        project: ProjectId,
        id: MemberId,
    ) -> StoreResult<Option<MemberRecord>>;
    /// The member of this handle.
    async fn member_by_handle(
        &mut self,
        project: ProjectId,
        handle: &Handle,
    ) -> StoreResult<Option<MemberRecord>>;
    /// Every member, removed ones included, ordered by handle.
    async fn members(&mut self, project: ProjectId) -> StoreResult<Vec<MemberRecord>>;
    /// Records the login the member is known by in the outside tracker, in place of any before.
    async fn set_external_login(
        &mut self,
        project: ProjectId,
        member: MemberId,
        login: &ExternalLogin,
    ) -> StoreResult<()>;
    /// Gives the member another role.
    async fn set_member_role(
        &mut self,
        project: ProjectId,
        member: MemberId,
        role: PersonRole,
    ) -> StoreResult<()>;
    /// Marks the member removed at `at`; a member removed before keeps their first time.
    async fn remove_member(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// When the member's last call was recorded, if one ever was.
    async fn last_call(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<OffsetDateTime>>;
    /// Records that the member called the service at `at`, in place of any earlier call.
    async fn record_call(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// When each member that ever had a call recorded last called, ordered by member.
    async fn last_calls(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, OffsetDateTime)>>;
}

/// API tokens.
#[async_trait]
pub trait TokenRows: Send {
    /// Stores a new token.
    async fn insert_token(&mut self, project: ProjectId, token: &TokenRecord) -> StoreResult<()>;
    /// The token of this hash, in whichever project it is.
    async fn token_by_hash(
        &mut self,
        hash: &TokenHash,
    ) -> StoreResult<Option<InProject<TokenRecord>>>;
    /// The token of this prefix.
    async fn token_by_prefix(
        &mut self,
        project: ProjectId,
        prefix: &TokenPrefix,
    ) -> StoreResult<Option<TokenRecord>>;
    /// Every token of a member, revoked ones included, oldest first.
    async fn tokens_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<TokenRecord>>;
    /// Marks the token revoked at `at`; a token already revoked keeps its first time.
    async fn revoke_token(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
}

/// Browser sessions.
#[async_trait]
pub trait UiSessionRows: Send {
    /// Stores a new browser session.
    async fn insert_ui_session(
        &mut self,
        project: ProjectId,
        session: &UiSessionRecord,
    ) -> StoreResult<()>;
    /// The browser session of this hash, in whichever project it is.
    async fn ui_session(
        &mut self,
        hash: &TokenHash,
    ) -> StoreResult<Option<InProject<UiSessionRecord>>>;
    /// Moves a browser session's end.
    async fn extend_ui_session(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        expires_at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Moves a browser session's end because its person proved again at `proved_at` who they are.
    async fn renew_ui_session(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        proved_at: OffsetDateTime,
        expires_at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Removes a browser session.
    async fn delete_ui_session(&mut self, project: ProjectId, hash: &TokenHash) -> StoreResult<()>;
    /// Removes every browser session of a member; answers how many.
    async fn delete_ui_sessions_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<u64>;
    /// Removes the browser sessions of every project that ended before `now`; answers how many.
    async fn delete_expired_ui_sessions(&mut self, now: OffsetDateTime) -> StoreResult<u64>;
}
