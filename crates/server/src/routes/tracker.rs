//! `PUT`, `GET` and `DELETE /v1/tracker/token` and `GET /v1/tracker/tokens`: the caller's own
//! GitHub token, which yw acts on GitHub with in their name, and, for an admin, where every
//! member's stands. The token travels only in the body of `PUT`, as plain text, and is never in an
//! answer or the log.
//!
//! `GET /v1/tracker/status`: where the project's writes to GitHub stand;
//! `POST /v1/tracker/comments`: a comment a member files on an issue or a pull request under a
//! key, posted once however often it is filed;
//! `POST /v1/tracker/labels`: an additive label for a verified event on an item's issue; and
//! `POST /v1/admin/tracker/actions/{id}/retry` and `…/cancel`: trying one of them again or dropping
//! it, for its author and for an admin.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::tracker_token::TrackerToken;
use yw_app::use_cases::{TrackerCommentInput, TrackerLabelInput};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::review::PrRef;
use yw_domain::tracker::{
    ActionTarget, AddIssueLabel, CommentBody, CommentKey, IssueLabel, IssueNumber, LabelEvent,
    LabelEventRef, LabelRun, TrackerRepo,
};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{action_in_path, parse_required, required};
use crate::http::AppState;
use crate::views::reply;
use crate::views::tracker::{ActionView, TokenLineView, TokenStatusView, TrackerStatusView};

/// The most a body of `PUT /v1/tracker/token` holds, in bytes.
pub const TOKEN_BODY_LIMIT: usize = 1024;

#[derive(Serialize)]
struct StatusAnswer {
    token: TokenStatusView,
}

/// The token the body is. The body is never quoted back nor logged, whatever is wrong with it.
fn token_of(body: Result<Bytes, BytesRejection>) -> Result<TrackerToken, ApiError> {
    let body = body.map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                "the body is larger than a token; send the token alone, as plain text",
            )
        } else {
            invalid_body()
        }
    })?;
    TrackerToken::from_bytes(&body).map_err(|_| invalid_body())
}

fn invalid_body() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "invalid_token_body",
        "the body is not a token; send the token alone, as plain text",
    )
}

/// Stores the token in the body as the caller's, once GitHub says whose it is, in place of the one
/// they had; answers where it stands.
///
/// # Errors
/// `invalid_token_body` (`400`) for a body that is not a token alone; `body_too_large` (`413`);
/// `tracker_off` (`409`) when the server keeps no tokens; `token_refused` (`422`) for a token
/// GitHub refuses; `tracker_unavailable` (`503`) when GitHub cannot be reached;
/// `token_scope_missing` (`422`, details: `missing`) for a token that lacks `repo` or `project`;
/// `token_login_taken` (`409`, details: `login`) for a login another member stores or is known
/// by; `token_login_mismatch` (`409`, details: `login`) for a login other than the caller's;
/// `forbidden` for an integration. Nothing is stored on any of them.
pub async fn set(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    let token = token_of(body)?;
    let status = state.app.set_tracker_token.execute(&actor, token).await?;
    Ok(reply(
        StatusCode::OK,
        &StatusAnswer {
            token: TokenStatusView::of(status),
        },
    ))
}

/// Where the caller's token stands.
///
/// # Errors
/// `tracker_off` (`409`) when the server keeps no tokens; `forbidden` for an integration.
pub async fn status(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let status = state.app.tracker_token_status.execute(&actor).await?;
    Ok(reply(
        StatusCode::OK,
        &StatusAnswer {
            token: TokenStatusView::of(status),
        },
    ))
}

#[derive(Serialize)]
struct ClearAnswer {
    removed: bool,
}

/// Deletes the caller's token; answers whether there was one.
///
/// # Errors
/// `tracker_off` (`409`) when the server keeps no tokens; `forbidden` for an integration.
pub async fn clear(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let removed = state.app.clear_tracker_token.execute(&actor).await?;
    Ok(reply(StatusCode::OK, &ClearAnswer { removed }))
}

#[derive(Serialize)]
struct ListAnswer {
    members: Vec<TokenLineView>,
}

/// Every person of the project by handle, with the login their token signs in as and whether it
/// is usable.
///
/// # Errors
/// `tracker_off` (`409`) when the server keeps no tokens; `forbidden` unless the caller is an
/// admin.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let lines = state.app.list_tracker_tokens.execute(&actor).await?;
    Ok(reply(
        StatusCode::OK,
        &ListAnswer {
            members: lines.into_iter().map(TokenLineView::of).collect(),
        },
    ))
}

#[derive(Serialize)]
struct TrackerAnswer {
    tracker: TrackerStatusView,
}

/// Where the project's writes to GitHub stand: how many are in each state, the tokens GitHub
/// asked yw to slow down for and until when, when the worker, the ingest and the forge last
/// ended a pass with what each could not read and how far the forge read each repository, and
/// the blocked and failed writes with their reasons and items.
///
/// # Errors
/// `tracker_off` (`409`) when the project names no tracker.
pub async fn tracker_status(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let report = state.app.tracker_status.execute(&actor).await?;
    Ok(reply(
        StatusCode::OK,
        &TrackerAnswer {
            tracker: TrackerStatusView::of(report),
        },
    ))
}

#[derive(Serialize)]
struct ActionAnswer {
    action: ActionView,
}

/// A comment a member files.
#[derive(Deserialize)]
pub struct CommentBodyFields {
    repo: Option<String>,
    number: Option<u64>,
    body: Option<String>,
    key: Option<String>,
}

/// Files the comment on issue or pull request `number` of `repo` under `key`, to be posted in the
/// caller's name with a marker naming the key: `201` with the write when it is filed now, `200`
/// with the write the caller filed under that key before on the same issue or pull request, which
/// is posted once however often it is filed.
///
/// # Errors
/// `forbidden` for an integration; `tracker_off` (`409`) when the project names no tracker;
/// `comment_key_taken` (`409`, details: `key`) when the key names another member's comment or
/// one on another issue or pull request; `unknown_repo` (`422`, details: `repo`) for a
/// repository the tracker does not list;
/// `invalid_request` for a missing or malformed field.
pub async fn comment(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<CommentBodyFields>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let input = TrackerCommentInput {
        repo: parse_required("repo", body.repo.as_deref(), TrackerRepo::parse)?,
        number: IssueNumber::new(required("number", body.number)?)
            .map_err(|reason| ApiError::invalid_field("number", &reason))?,
        key: parse_required("key", body.key.as_deref(), CommentKey::parse)?,
        body: parse_required("body", body.body.as_deref(), CommentBody::parse)?,
    };
    let filed = state
        .app
        .file_tracker_comment
        .execute(&actor, input)
        .await?;
    let status = if filed.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(reply(
        status,
        &ActionAnswer {
            action: ActionView::of(filed.line),
        },
    ))
}

/// An issue label a member files for a verified event.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelBodyFields {
    item: Option<u64>,
    repo: Option<String>,
    number: Option<u64>,
    pr: Option<String>,
    checked_sha: Option<String>,
    run: Option<String>,
    event: Option<LabelEvent>,
    event_ref: Option<String>,
    label: Option<String>,
}

/// Queues an additive issue label for the caller's recorded pull request.
///
/// # Errors
/// Refuses a missing or malformed field, a project with tracking disabled, an issue that is
/// unrelated to the item, a pull request the caller did not record, or conflicting replay.
pub async fn label(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<LabelBodyFields>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let item = required("item", body.item)?;
    if item == 0 || i64::try_from(item).is_err() {
        return Err(ApiError::invalid_field("item", &"name a positive item id"));
    }
    let input = TrackerLabelInput {
        item: ItemId(item),
        label: AddIssueLabel {
            target: ActionTarget {
                repo: parse_required("repo", body.repo.as_deref(), TrackerRepo::parse)?,
                number: IssueNumber::new(required("number", body.number)?)
                    .map_err(|reason| ApiError::invalid_field("number", &reason))?,
            },
            pr: parse_required("pr", body.pr.as_deref(), PrRef::parse)?,
            checked_sha: parse_required(
                "checked_sha",
                body.checked_sha.as_deref(),
                CommitSha::parse,
            )?,
            run: parse_required("run", body.run.as_deref(), LabelRun::parse)?,
            event: required("event", body.event)?,
            event_ref: parse_required(
                "event_ref",
                body.event_ref.as_deref(),
                LabelEventRef::parse,
            )?,
            label: parse_required("label", body.label.as_deref(), IssueLabel::parse)?,
        },
    };
    let filed = state.app.file_tracker_label.execute(&actor, input).await?;
    let status = if filed.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(reply(
        status,
        &ActionAnswer {
            action: ActionView::of(filed.line),
        },
    ))
}

/// Queues a blocked or failed write again, every attempt back; one blocked because its author
/// left the project is written with the caller's token from then on. Answers the write.
///
/// # Errors
/// `forbidden` unless the caller filed it or is an admin; `tracker_off` (`409`) when the project
/// names no tracker; `not_found` for an id the project has no write of; `tracker_action_state` (`409`,
/// details: `action`, `state`) unless it is blocked or failed.
pub async fn retry(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(id) = path?;
    let action = action_in_path(&id)?;
    let retried = state
        .app
        .retry_tracker_action
        .execute(&actor, action)
        .await?;
    Ok(reply(
        StatusCode::OK,
        &ActionAnswer {
            action: ActionView::of(retried),
        },
    ))
}

/// Drops a write that waits, is blocked or failed, so it is never made. Answers the write.
///
/// # Errors
/// `forbidden` unless the caller filed it or is an admin; `tracker_off` (`409`) when the project
/// names no tracker; `not_found` for an id the project has no write of; `tracker_action_state` (`409`,
/// details: `action`, `state`) for a write running, done or cancelled.
pub async fn cancel(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(id) = path?;
    let action = action_in_path(&id)?;
    let cancelled = state
        .app
        .cancel_tracker_action
        .execute(&actor, action)
        .await?;
    Ok(reply(
        StatusCode::OK,
        &ActionAnswer {
            action: ActionView::of(cancelled),
        },
    ))
}
