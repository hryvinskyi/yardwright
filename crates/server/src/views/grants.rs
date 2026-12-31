//! Grants, and the requests for them that wait for a holder's decision.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::NamedGrant;
use yw_app::use_cases::PendingGrantAsk;
use yw_domain::area::QualifiedArea;
use yw_domain::grant::GrantDecision;
use yw_domain::handle::Handle;
use yw_domain::ids::{GrantId, ItemId, MessageId, ThreadId};

use crate::views::ItemNameView;

/// A grant.
#[derive(Debug, Serialize)]
pub struct GrantView {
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
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
    /// Who decided it: `holder`, or why yw gave it on the holder's behalf (`untouched`,
    /// `in_review`, `idle`, `waited`).
    pub decided: GrantDecision,
}

impl GrantView {
    /// The view of a grant.
    pub fn of(named: NamedGrant) -> Self {
        Self {
            id: named.record.id,
            item: named.record.grant.item,
            area: named.record.grant.area,
            from: named.from,
            to: named.to,
            created_at: named.record.created_at,
            decided: named.record.decided,
        }
    }
}

/// A grant asked of the caller that waits for their decision.
#[derive(Debug, Serialize)]
pub struct GrantAskView {
    /// The conversation that asks.
    pub thread_id: ThreadId,
    /// The message that asked.
    pub message_id: MessageId,
    /// Who asks, and would be the grantee.
    pub asker: Handle,
    /// The asker's item, the grant's item.
    pub item: ItemNameView,
    /// The area.
    pub area: QualifiedArea,
    /// The item of the caller's claim that holds the area.
    pub holder_item: ItemNameView,
    /// When it was asked.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub asked_at: OffsetDateTime,
    /// Whether yw left it to the caller for good and no longer decides it on their behalf.
    pub left_to_holder: bool,
}

impl GrantAskView {
    /// The view of a grant request waiting for the caller.
    pub fn of(ask: PendingGrantAsk) -> Self {
        Self {
            thread_id: ask.thread,
            message_id: ask.message,
            asker: ask.asker,
            item: ItemNameView::of(ask.item),
            area: ask.area,
            holder_item: ItemNameView::of(ask.holder_item),
            asked_at: ask.asked_at,
            left_to_holder: ask.left_to_holder,
        }
    }
}
