//! `POST /v1/admin/members`, `PATCH` and `DELETE /v1/admin/members/{handle}`,
//! `GET /v1/admin/members/{handle}/holdings`, `POST /v1/admin/members/{handle}/tokens`,
//! `DELETE /v1/admin/tokens/{prefix}`,
//! `DELETE /v1/admin/threads/{id}`, `PUT /v1/admin/settings` and
//! `POST /v1/admin/items/{id}/force-release`: managing a project. Every route refuses a caller who
//! is no admin before it reads the request, so the refusal is the same whatever was sent.

mod members;
mod settings;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use yw_app::token::TokenPrefix;
use yw_domain::ids::ThreadId;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{item_in_path, thread_in_path};
use crate::http::AppState;
use crate::views::{ClaimView, ItemNameView, TokenView, reply};

pub use members::{
    MemberBody, RoleBody, add_member, change_role, holdings, remove_member, rotate_token,
};
pub use settings::apply_settings;

#[derive(Serialize)]
struct DeletedAnswer {
    thread_id: ThreadId,
    messages: u64,
}

/// Deletes a conversation of the project at once, with every message in it, whether or not the
/// admin may read it; the log keeps a `thread_deleted` event with its id alone.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `not_found` for an id the project has no thread of.
pub async fn delete_thread(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Path(text) = path?;
    let thread = thread_in_path(&text)?;
    let deleted = state.app.delete_thread.execute(&actor, thread).await?;
    Ok(reply(
        StatusCode::OK,
        &DeletedAnswer {
            thread_id: deleted.thread,
            messages: deleted.messages,
        },
    ))
}

#[derive(Serialize)]
struct TokenAnswer {
    token: TokenView,
}

/// Revokes the project's token whose prefix is `prefix`: the 8 characters after the token's marker,
/// given alone, as they are listed even when they begin with a marker's characters, or after
/// either marker a token may carry (`yw_`, or `dibs_` for a token issued under the program's older
/// name). Revoking a revoked token changes nothing.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `not_found` for a prefix no token of the project has.
pub async fn revoke_token(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Path(text) = path?;
    let prefix = TokenPrefix::parse(&text).map_err(|_| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "there is no token with that prefix",
        )
    })?;
    let revoked = state.app.revoke_token.execute(&actor, prefix).await?;
    Ok(reply(
        StatusCode::OK,
        &TokenAnswer {
            token: TokenView::of(revoked),
        },
    ))
}

#[derive(Serialize)]
struct ReleasedAnswer {
    /// The claim that ended.
    claim: ClaimView,
    /// The item it was on.
    item: ItemNameView,
}

/// Ends any member's claim on the item; the item is open again.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `not_found` for an id the project has no item of;
/// `no_claim` (`409`) when nobody holds the item.
pub async fn force_release(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Path(id) = path?;
    let item = item_in_path(&id)?;
    let ended = state.app.force_release.execute(&actor, item).await?;
    Ok(reply(
        StatusCode::OK,
        &ReleasedAnswer {
            claim: ClaimView::of(ended.claim),
            item: ItemNameView::of(ended.item),
        },
    ))
}
