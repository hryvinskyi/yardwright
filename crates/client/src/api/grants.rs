//! The grants: one member lets another edit inside an area they hold.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::grant::GrantDecision;
use yw_domain::handle::Handle;
use yw_domain::ids::{GrantId, ItemId, MessageId, ThreadId};

use super::ItemName;

/// `POST /v1/grants`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrantRequest {
    /// The grantee's work item.
    pub item: ItemId,
    /// The area, as a person names it.
    pub area: String,
    /// The grantee.
    pub to: Handle,
}

/// A grant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    /// Its id.
    pub id: GrantId,
    /// The grantee's work item.
    pub item: ItemId,
    /// The area.
    pub area: QualifiedArea,
    /// The holder who granted.
    pub from: Handle,
    /// The member who may edit.
    pub to: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Who decided it, by its code: `holder`, or why yw gave it on the holder's behalf. Kept as
    /// the server sends it, so that a reason this client does not know yet still reads; `None`
    /// from a server that does not say.
    #[serde(default)]
    pub decided: Option<String>,
}

impl Grant {
    /// Who decided the grant, when this client knows the code (see [`decided_by`]).
    pub fn decision(&self) -> Option<GrantDecision> {
        decided_by(self.decided.as_deref())
    }
}

/// The decision a grant's `decided` code names, when this client knows it; `None` for no code or
/// one added after this client.
pub fn decided_by(code: Option<&str>) -> Option<GrantDecision> {
    code.and_then(|code| GrantDecision::parse(code).ok())
}

/// `POST /v1/grants`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Granted {
    /// The grant.
    pub grant: Grant,
    /// `false` when the same grant existed.
    pub created: bool,
    /// The grantee's item.
    #[serde(default)]
    pub item: Option<ItemName>,
}

/// `POST /v1/grant-requests`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrantAskRequest {
    /// The caller's work item, the work that needs the edit.
    pub item: ItemId,
    /// The area, as a person names it.
    pub area: String,
}

/// What asking for a grant came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskOutcome {
    /// The holder was asked, in a conversation about the item of their claim.
    Asked,
    /// No live claim holds the area; the caller can claim it.
    Free,
    /// A live claim of the caller's own holds the area.
    Own,
    /// The holder's grant to the caller is already in force.
    Granted,
}

/// `POST /v1/grant-requests`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantAsked {
    /// What asking came to.
    pub outcome: AskOutcome,
    /// The holder asked, or who granted; `None` for an area that is free or the caller's own.
    pub holder: Option<Handle>,
    /// The item of the holder's claim that holds the area.
    pub holder_item: Option<ItemName>,
    /// The conversation that asks the holder, also when yw granted the request on the holder's
    /// behalf.
    pub thread_id: Option<ThreadId>,
    /// The caller's item.
    pub item: ItemName,
    /// The area.
    pub area: QualifiedArea,
    /// The grant yw gave on the holder's behalf as it was asked; `None` otherwise.
    #[serde(default)]
    pub grant_id: Option<GrantId>,
    /// Why yw gave that grant, by its code, kept as the server sends it so that a reason this
    /// client does not know yet still reads; `None` as `grant_id` is.
    #[serde(default)]
    pub decided: Option<String>,
}

impl GrantAsked {
    /// Why yw gave the grant on the holder's behalf, when it gave one and this client knows the
    /// code (see [`decided_by`]).
    pub fn decision(&self) -> Option<GrantDecision> {
        decided_by(self.decided.as_deref())
    }
}

/// `DELETE /v1/grants/{id}`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revoked {
    /// The grant withdrawn, by its grantor or an admin.
    pub grant: Grant,
}

/// A grant asked of the caller that waits for their decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantAsk {
    /// The conversation that asks.
    pub thread_id: ThreadId,
    /// The message that asked.
    pub message_id: MessageId,
    /// Who asks, and would be the grantee.
    pub asker: Handle,
    /// The asker's item, the grant's item.
    pub item: ItemName,
    /// The area.
    pub area: QualifiedArea,
    /// The item of the caller's claim that holds the area.
    pub holder_item: ItemName,
    /// When it was asked.
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
    /// Whether yw leaves it to the caller and never grants it on their behalf, because a revoke
    /// of theirs stands against it; `false` from a server that does not say.
    #[serde(default)]
    pub left_to_holder: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_grant_reads_who_decided_it_leniently() {
        let grant = |decided: serde_json::Value| -> Grant {
            let mut value = json!({
                "id": 7, "item": 2, "area": "api:billing", "from": "alice", "to": "bob",
                "created_at": "2026-03-02T09:00:00Z",
            });
            if !decided.is_null() {
                value["decided"] = decided;
            }
            serde_json::from_value(value).unwrap()
        };
        assert_eq!(
            grant(json!("in_review")).decision(),
            Some(GrantDecision::InReview)
        );
        assert_eq!(
            grant(json!("holder")).decision(),
            Some(GrantDecision::Holder)
        );
        let later = grant(json!("a_reason_added_later"));
        assert_eq!(later.decided.as_deref(), Some("a_reason_added_later"));
        assert_eq!(later.decision(), None, "an unknown reason still reads");
        assert_eq!(grant(serde_json::Value::Null).decided, None);

        let asked: GrantAsked = serde_json::from_value(json!({
            "outcome": "asked", "holder": "alice", "holder_item": null, "thread_id": 31,
            "item": {"id": 2, "ref": null, "title": "Search"}, "area": "api:billing",
        }))
        .unwrap();
        assert_eq!((asked.grant_id, asked.decision()), (None, None));
    }
}
