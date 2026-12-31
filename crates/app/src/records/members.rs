//! Members, their tokens and their browser sessions.

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::MemberId;
use yw_domain::member::{DisplayName, ExternalLogin, Role};

use crate::token::{TokenHash, TokenPrefix};

/// A member of a project: a person, or an integration bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRecord {
    /// Its id.
    pub id: MemberId,
    /// The handle, unique within the project.
    pub handle: Handle,
    /// The name it is shown by.
    pub display_name: DisplayName,
    /// Its login in an outside system, when it has one.
    pub external_login: Option<ExternalLogin>,
    /// What it may do.
    pub role: Role,
    /// When it joined.
    pub created_at: OffsetDateTime,
    /// When it was removed from the project, if it was. A removed member is kept, so the records
    /// that name them still read, but takes part in nothing any more.
    pub removed_at: Option<OffsetDateTime>,
}

impl MemberRecord {
    /// Whether the member is still in the project.
    pub fn is_present(&self) -> bool {
        self.removed_at.is_none()
    }
}

/// An API token of a member, kept as its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRecord {
    /// The hash of the token; unique among all tokens.
    pub hash: TokenHash,
    /// The token's prefix; unique within the project.
    pub prefix: TokenPrefix,
    /// The member it authenticates.
    pub member: MemberId,
    /// When it was issued.
    pub created_at: OffsetDateTime,
    /// When it was revoked, if it was.
    pub revoked_at: Option<OffsetDateTime>,
    /// The hash of the key it was asked for with, when the request had one: the same request sent
    /// again is known by it.
    pub again_key: Option<TokenHash>,
}

impl TokenRecord {
    /// Whether the token still authenticates.
    pub fn is_active(&self) -> bool {
        self.revoked_at.is_none()
    }
}

/// A browser session, kept as the hash of its id and bound to the token that opened it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiSessionRecord {
    /// The hash of the session id; unique among all browser sessions.
    pub hash: TokenHash,
    /// The member signed in.
    pub member: MemberId,
    /// The hash of the token that opened it.
    pub token: TokenHash,
    /// When the person of this browser last proved who they are; using the session proves nothing.
    pub proved_at: OffsetDateTime,
    /// When it ends unless it is used before then.
    pub expires_at: OffsetDateTime,
}
