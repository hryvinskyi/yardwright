//! The ticket that signs a browser in.

use serde::Deserialize;
use time::OffsetDateTime;

use crate::token::Token;

/// A ticket just issued. It signs in whoever uses it first, as the member who asked for it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SignInTicket {
    /// Its secret.
    pub ticket: Token,
    /// Until when it works, unless a newer one ends it.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}
