//! What the routes answer: the results of the use cases written as JSON. Members are named by the
//! handle the use case read beside each id, ids are numbers, times are RFC 3339 in UTC, areas are
//! `repo:area`.

use std::collections::BTreeSet;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::{ItemName, NamedItem};
use yw_app::records::{MemberRecord, SessionRecord};
use yw_domain::area::QualifiedArea;
use yw_domain::delivery::Delivery;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::item::{
    ExternalRef, ItemRepository, ItemState, ItemStatus, Priority, SourceId, SourceStatus, Title,
};
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::message::SessionLabel;
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::session::{AgentLabel, HostName};

use crate::error::ApiError;

mod claims;
mod conversations;
pub mod documents;
mod events;
pub mod files;
mod grants;
pub mod items;
pub mod knowledge;
pub mod labels;
pub mod notify;
pub mod proposals;
mod ready;
pub mod slots;
mod tokens;
pub mod tracker;
mod verdicts;
pub mod worktrees;

pub use claims::{
    ClaimView, HeldItemView, OverlapItemView, OverlapOrderView, OverlapView, PendingView,
    ReviewView, WideScopeView,
};
pub use conversations::{
    AckView, DeliverableView, MessageView, NoSessionAtWorkView, RecipientAckView,
    RecipientStatusView, ThreadSummaryView, ThreadView, UnackedView, UnreadConversationsView,
};
pub use events::EventView;
pub use grants::{GrantAskView, GrantView};
pub use ready::{ExcludedItemView, NotReadyView, ReadyItemView, ReadyView};
pub use tokens::TokenView;
pub use verdicts::{HolderView, PathVerdictView, VerdictView};

/// The answer to a change that leaves nothing to tell: an empty object.
#[derive(Serialize)]
pub struct Done {}

/// `value` as JSON, for an answer or for a page to hold.
///
/// # Errors
/// The internal error for a value that cannot be written.
pub fn json<T: Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(|error| {
        tracing::error!(error = %error, "an answer could not be written");
        ApiError::internal()
    })
}

/// A JSON answer of this status. A value that cannot be written answers the internal error.
pub fn reply<T: Serialize>(status: StatusCode, value: &T) -> Response {
    match json(value) {
        Ok(body) => (
            status,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )],
            body,
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}

/// A member.
#[derive(Debug, Serialize)]
pub struct MemberView {
    /// The handle.
    pub handle: Handle,
    /// The name shown.
    pub display_name: DisplayName,
    /// The login elsewhere.
    pub external_login: Option<ExternalLogin>,
    /// The role.
    pub role: Role,
}

impl MemberView {
    /// The view of a member.
    pub fn of(member: &MemberRecord) -> Self {
        Self {
            handle: member.handle.clone(),
            display_name: member.display_name.clone(),
            external_login: member.external_login.clone(),
            role: member.role,
        }
    }
}

/// A session.
#[derive(Debug, Serialize)]
pub struct SessionView {
    /// Its id.
    pub session_id: SessionId,
    /// Its machine.
    pub host: HostName,
    /// Its label.
    pub label: SessionLabel,
    /// The kind of agent it runs.
    pub agent: AgentLabel,
    /// Whether it can be woken while idle.
    pub push: bool,
    /// When it was last seen.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub last_seen: OffsetDateTime,
}

impl SessionView {
    /// The view of a session.
    pub fn of(session: SessionRecord) -> Self {
        Self {
            session_id: session.id,
            host: session.host,
            label: session.label,
            agent: session.agent,
            push: session.push,
            last_seen: session.last_seen,
        }
    }
}

/// A work item.
#[derive(Debug, Serialize)]
pub struct ItemView {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Where it stands.
    pub status: ItemStatus,
    /// The project's repository it belongs to, when its reference names a listed one.
    pub repo: Option<RepoId>,
    /// The repository its reference names when the project does not list it.
    pub unlisted_remote: Option<RemoteUrl>,
    /// How soon it should be done: 0 to 4, lower is sooner.
    pub priority: Priority,
    /// The areas the work will probably touch.
    pub areas_hint: BTreeSet<QualifiedArea>,
    /// The outside tracker's own state of it.
    pub source_status: Option<SourceStatus>,
    /// Whether the outside tracker closed it.
    pub closed: bool,
    /// The importer's source that lists it.
    pub source: Option<SourceId>,
    /// Who created it.
    pub created_by: Handle,
    /// The tracker login its issue was opened under, when it was made from an issue someone who
    /// is no member opened; its creator is then the project's tracker reader. Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracker_author: Option<ExternalLogin>,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub created_at: OffsetDateTime,
}

impl ItemView {
    /// The view of an item.
    pub fn of(named: NamedItem) -> Self {
        let item = named.item;
        let (repo, unlisted_remote) = match item.repository {
            ItemRepository::Listed(repo) => (Some(repo), None),
            ItemRepository::Unlisted(remote) => (None, Some(remote)),
            ItemRepository::Unnamed => (None, None),
        };
        Self {
            id: item.id,
            external_ref: item.external_ref,
            title: item.title,
            status: item.status,
            repo,
            unlisted_remote,
            priority: item.priority,
            areas_hint: item.areas_hint,
            source_status: item.source_status,
            closed: item.closed,
            source: item.source,
            created_by: named.created_by,
            tracker_author: item.tracker_author,
            created_at: item.created_at,
        }
    }

    /// The view of an item as its aggregate holds it, with its creator's handle.
    pub fn of_state(state: ItemState, created_by: Handle) -> Self {
        let (repo, unlisted_remote) = match state.repository {
            ItemRepository::Listed(repo) => (Some(repo), None),
            ItemRepository::Unlisted(remote) => (None, Some(remote)),
            ItemRepository::Unnamed => (None, None),
        };
        Self {
            id: state.id,
            external_ref: state.external_ref,
            title: state.title,
            status: state.status,
            repo,
            unlisted_remote,
            priority: state.priority,
            areas_hint: state.areas_hint,
            source_status: state.source_status,
            closed: state.closed,
            source: state.source,
            created_by,
            tracker_author: state.tracker_author,
            created_at: state.created_at,
        }
    }
}

/// An item another answer mentions: its id, reference, title and tracker page.
#[derive(Debug, Serialize)]
pub struct ItemNameView {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// The tracker's page for it.
    pub link: Option<String>,
}

impl ItemNameView {
    /// The view of a mentioned item.
    pub fn of(name: ItemName) -> Self {
        Self {
            id: name.id,
            external_ref: name.external_ref,
            title: name.title,
            link: name.link,
        }
    }
}

/// One delivery claimed: what, by which session, and when.
#[derive(Debug, Serialize)]
pub struct DeliveryView {
    /// The subject's key: a message id, or `offer:<slot>:<deadline>`.
    pub subject: String,
    /// The session that delivers it.
    pub session_id: SessionId,
    /// When it was claimed.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
}

impl DeliveryView {
    /// The view of a delivery.
    pub fn of(delivery: &Delivery) -> Self {
        Self {
            subject: delivery.subject.key(),
            session_id: delivery.session,
            at: delivery.at,
        }
    }
}
