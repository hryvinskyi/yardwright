//! Grants of areas, the requests for them, and what wide claims ask.

use time::OffsetDateTime;

use yw_domain::grant::{AskedGrant, Grant, GrantDecision};
use yw_domain::ids::GrantId;
use yw_domain::wide::WideAsk;

impl AsRef<Grant> for GrantRecord {
    fn as_ref(&self) -> &Grant {
        &self.grant
    }
}

/// A stored grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRecord {
    /// Its id.
    pub id: GrantId,
    /// What was granted.
    pub grant: Grant,
    /// When.
    pub created_at: OffsetDateTime,
    /// Who decided it: the holder, or yw on the holder's behalf and why.
    pub decided: GrantDecision,
}

/// A stored request for a grant, with whether yw left it to its holder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedGrantRecord {
    /// The request.
    pub asked: AskedGrant,
    /// Whether yw left it to its holder for good and no longer decides it on their behalf: a
    /// revoke between its asker and its holder in its area sticks, or its holder answered it before
    /// yw decided requests on holders' behalf. The holder still decides it, and it is settled
    /// once it closes as any other.
    pub left_to_holder: bool,
}

/// A stored announcement of a wide claim, with whether yw left it to its holder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WideAskRecord {
    /// The announcement.
    pub ask: WideAsk,
    /// Whether yw left it to its holder for good and never acknowledges it on their behalf: a
    /// revoke between the wide claim's member and its holder in one of its areas sticks, or its
    /// holder answered it before yw acknowledged announcements on holders' behalf. The holder
    /// may still acknowledge it, and it is settled once it closes as any other.
    pub left_to_holder: bool,
}
