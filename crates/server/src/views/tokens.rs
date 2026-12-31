//! Tokens, as they are shown after they were issued.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::NamedToken;
use yw_domain::handle::Handle;

/// A token, named by its prefix; never the secret itself.
#[derive(Debug, Serialize)]
pub struct TokenView {
    /// Its prefix.
    pub prefix: String,
    /// The member it authenticates.
    pub member: Handle,
    /// When it was issued.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
    /// When it was revoked.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub revoked_at: Option<OffsetDateTime>,
}

impl TokenView {
    /// The view of a token.
    pub fn of(named: NamedToken) -> Self {
        Self {
            prefix: named.record.prefix.as_str().to_owned(),
            member: named.member,
            created_at: named.record.created_at,
            revoked_at: named.record.revoked_at,
        }
    }
}
