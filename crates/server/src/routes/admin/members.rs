//! The members of the project: who is added, what role they have, their tokens and their removal.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::token::SecretToken;
use yw_app::use_cases::{ChangeRoleInput, CreateMemberInput, NewMember};
use yw_domain::handle::Handle;
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::slot::SlotName;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_person_role, parse_required, parse_role};
use crate::http::AppState;
use crate::views::{ItemNameView, MemberView, reply};

/// The body of `POST /v1/admin/members`.
#[derive(Deserialize)]
pub struct MemberBody {
    handle: Option<String>,
    display_name: Option<String>,
    external_login: Option<String>,
    role: Option<String>,
}

/// A member with the token just issued to them. The token is shown in this answer only; the
/// service keeps its hash.
#[derive(Serialize)]
pub(super) struct EnrolledAnswer {
    member: MemberView,
    token: String,
}

impl EnrolledAnswer {
    fn of(member: MemberView, token: &SecretToken) -> Self {
        Self {
            member,
            token: token.expose().to_owned(),
        }
    }
}

/// Adds a member to the caller's project with `role` (`member` when absent, `admin`, or
/// `importer` for an integration) and answers `201` with the member and their first token.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `handle_taken` (`409`); `invalid_request` for a
/// missing or invalid field.
pub async fn add_member(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<MemberBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Json(body) = body?;
    let input = CreateMemberInput {
        member: NewMember {
            handle: parse_required("handle", body.handle.as_deref(), Handle::parse)?,
            display_name: parse_required(
                "display_name",
                body.display_name.as_deref(),
                DisplayName::parse,
            )?,
            external_login: body
                .external_login
                .as_deref()
                .map(|text| parse("external_login", text, ExternalLogin::parse))
                .transpose()?,
        },
        role: body
            .role
            .as_deref()
            .map(|text| parse("role", text, parse_role))
            .transpose()?
            .unwrap_or(Role::Member),
    };
    let created = state.app.create_member.execute(&actor, input).await?;
    Ok(reply(
        StatusCode::CREATED,
        &EnrolledAnswer::of(MemberView::of(&created.member), &created.token),
    ))
}

/// The body of `PATCH /v1/admin/members/{handle}`.
#[derive(Deserialize)]
pub struct RoleBody {
    role: Option<String>,
    was: Option<String>,
}

#[derive(Serialize)]
pub(super) struct RoleAnswer {
    member: MemberView,
    /// How many of their open invitations were withdrawn, because only an admin invites.
    invitations_withdrawn: u64,
}

/// Gives the person with this handle `role`, `admin` or `member`, and answers them as they are then.
/// `was` is the role the caller saw them have. Asking for the role they have already changes nothing,
/// whatever `was` says.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `invalid_request` for a missing or invalid field;
/// `not_found` for a handle the project has no member of; `role_fixed` for an integration,
/// `role_changed_meanwhile` when `was` is no longer their role, and `last_admin` for the only admin
/// (`409`).
pub async fn change_role(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<RoleBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Path(text) = path?;
    let Json(body) = body?;
    let input = ChangeRoleInput {
        member: Handle::parse(&text).map_err(|_| no_member(&text))?,
        was: parse_required("was", body.was.as_deref(), parse_role)?,
        to: parse_required("role", body.role.as_deref(), parse_person_role)?,
    };
    let changed = state.app.change_role.execute(&actor, input).await?;
    Ok(reply(
        StatusCode::OK,
        &RoleAnswer {
            member: MemberView::of(&changed.member),
            invitations_withdrawn: changed.invitations_withdrawn,
        },
    ))
}

#[derive(Serialize)]
pub(super) struct HoldingsAnswer {
    items: usize,
    slots: Vec<SlotName>,
    /// How many worktrees of their pools are taken.
    worktrees: usize,
    runs_at_work: usize,
    saved_texts: usize,
    /// How many of their invitations are open.
    invitations: usize,
}

/// Answers what the member with this handle holds, which their removal releases, stops or deletes.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `not_found` for a handle the project has no member of.
pub async fn holdings(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Path(text) = path?;
    let handle = Handle::parse(&text).map_err(|_| no_member(&text))?;
    let held = state.app.member_holdings.execute(&actor, &handle).await?;
    Ok(reply(
        StatusCode::OK,
        &HoldingsAnswer {
            items: held.items,
            slots: held.slots,
            worktrees: held.worktrees,
            runs_at_work: held.runs_at_work,
            saved_texts: held.saved_texts,
            invitations: held.invitations,
        },
    ))
}

/// Revokes every token of the member with this handle and issues a new one, answered `201` with
/// the member. Browser sessions the old tokens opened end with them.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `not_found` for a handle the project has no member
/// of.
pub async fn rotate_token(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Path(text) = path?;
    let handle = Handle::parse(&text).map_err(|_| no_member(&text))?;
    let rotated = state.app.rotate_token.execute(&actor, &handle).await?;
    Ok(reply(
        StatusCode::CREATED,
        &EnrolledAnswer::of(MemberView::of(&rotated.member), &rotated.token),
    ))
}

#[derive(Serialize)]
pub(super) struct LeftSlots {
    held: Vec<SlotName>,
    waited: Vec<SlotName>,
    offered: Vec<SlotName>,
}

#[derive(Serialize)]
pub(super) struct RemovedAnswer {
    member: MemberView,
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    removed_at: Option<OffsetDateTime>,
    released: Vec<ItemNameView>,
    slots: LeftSlots,
    /// How many holds of their worktree pools ended.
    worktrees: usize,
    tokens_revoked: u64,
    ui_sessions_ended: u64,
    /// How many of their open invitations were withdrawn, because nobody joins by the word of somebody
    /// who left.
    invitations_withdrawn: u64,
}

/// Removes the member with this handle from the project, in one transaction: their tokens are
/// revoked and their browser sessions end, their claims are released, their holds, places in
/// queues and offers among the slots end, the holds of their worktree pools end, their open invitations
/// are withdrawn, and yw tells the project what was released. Their messages stay. Answers what went with
/// them.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `not_found` for a handle the project has no member
/// of, or one removed before; `self_removal` (`409`) for the caller's own handle.
pub async fn remove_member(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Path(text) = path?;
    let handle = Handle::parse(&text).map_err(|_| no_member(&text))?;
    let removed = state.app.remove_member.execute(&actor, &handle).await?;
    Ok(reply(
        StatusCode::OK,
        &RemovedAnswer {
            member: MemberView::of(&removed.member),
            removed_at: removed.member.removed_at,
            released: removed.released.into_iter().map(ItemNameView::of).collect(),
            slots: LeftSlots {
                held: removed.slots.held,
                waited: removed.slots.waited,
                offered: removed.slots.offered,
            },
            worktrees: removed.worktrees,
            tokens_revoked: removed.tokens_revoked,
            ui_sessions_ended: removed.ui_sessions_ended,
            invitations_withdrawn: removed.invitations_withdrawn,
        },
    ))
}

pub(super) fn no_member(text: &str) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "not_found",
        &format!("there is no member '{text}'"),
    )
}
