//! The members of a project and their tokens, as an admin manages them.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::member::{DisplayName, ExternalLogin, PersonRole, Role};
use yw_domain::slot::SlotName;

use crate::api::ItemName;
use crate::token::Token;

/// A member of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The handle.
    pub handle: Handle,
    /// The name shown.
    pub display_name: DisplayName,
    /// The login elsewhere.
    pub external_login: Option<ExternalLogin>,
    /// The role.
    pub role: Role,
}

/// `POST /v1/admin/members`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewMember {
    /// The handle.
    pub handle: Handle,
    /// The name shown.
    pub display_name: DisplayName,
    /// The login elsewhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_login: Option<ExternalLogin>,
    /// The role.
    pub role: Role,
}

/// A member with the token just issued to them; the token is shown in this answer only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enrolled {
    /// The member.
    pub member: Member,
    /// Their new token.
    pub token: Token,
}

/// `PATCH /v1/admin/members/{handle}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ChangeRole {
    /// The role they get.
    pub role: PersonRole,
    /// The role the caller saw them have.
    pub was: Role,
}

/// `PATCH /v1/admin/members/{handle}`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleChanged {
    /// The member as they are then.
    pub member: Member,
    /// How many of their open invitations were withdrawn, because only an admin invites.
    pub invitations_withdrawn: u64,
}

/// What removing a member took from them among the slots.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftSlots {
    /// The slots they held.
    pub held: Vec<SlotName>,
    /// The slots they waited for.
    pub waited: Vec<SlotName>,
    /// The slots on offer to them.
    pub offered: Vec<SlotName>,
}

/// `DELETE /v1/admin/members/{handle}`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberRemoved {
    /// The member.
    pub member: Member,
    /// When they were removed.
    #[serde(with = "time::serde::rfc3339::option")]
    pub removed_at: Option<OffsetDateTime>,
    /// The items whose claims were released.
    pub released: Vec<ItemName>,
    /// What they had among the slots.
    pub slots: LeftSlots,
    /// How many tokens were revoked.
    pub tokens_revoked: u64,
    /// How many browser sessions ended.
    pub ui_sessions_ended: u64,
    /// How many of their open invitations were withdrawn; 0 from a server that does not say.
    #[serde(default)]
    pub invitations_withdrawn: u64,
}

/// A token, named by its prefix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenInfo {
    /// Its prefix.
    pub prefix: String,
    /// The member it authenticates.
    pub member: Handle,
    /// When it was issued.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When it was revoked.
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<OffsetDateTime>,
}

/// `DELETE /v1/admin/tokens/{prefix}`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenRevoked {
    /// The token.
    pub token: TokenInfo,
}
