//! `POST /ui/api/session`: a signed-in browser goes on as somebody else, such as the admin of a project
//! just made, whose token the page has and the person need not paste.
//!
//! The answer sets the cookie of the session it opened. So the route stands beside the others behind the
//! door, which keep the cookie of the session they were asked with.

use std::time::Instant;

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::AppError;
use yw_domain::ids::MemberId;

use crate::auth::ClientAddress;
use crate::error::ApiError;
use crate::fields::required;
use crate::http::AppState;
use crate::rate_limit::retry_after_secs;
use crate::ui::api::carries_form_token;
use crate::ui::session::{ScriptSession, session_cookie};
use crate::views::reply;

/// Whose session the browser is to have.
#[derive(Deserialize)]
pub struct SessionBody {
    token: Option<String>,
}

/// Who the browser is signed in as from now on.
#[derive(Serialize)]
struct SessionAnswer {
    member: MemberId,
}

/// Signs the browser in as the member of `token` in place of whoever it is signed in as, and ends the
/// session it had. A refusal leaves that session as it is.
///
/// # Errors
/// `form_expired` (`403`) unless a page of the session asks; `too_many_attempts`; `token_signs_nobody_in`
/// (`422`) for a token that signs nobody in, which spends from the address's allowance; `forbidden` for
/// an integration's. A body that cannot be read is refused without a word of it in the log.
pub(super) async fn change(
    State(state): State<AppState>,
    ScriptSession(session): ScriptSession,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    body: Result<Json<SessionBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    carries_form_token(&session, &headers)?;
    let Json(body) = body.map_err(|refused| ApiError::unread_body(&refused))?;
    let token = required("token", body.token)?;
    state
        .limiter
        .admit(client, Instant::now())
        .map_err(|wait| ApiError::too_many_attempts(retry_after_secs(wait)))?;
    let opening = state
        .app
        .open_ui_session
        .execute(token.trim(), Some(session.secret()));
    let opened = opening.await.map_err(|error| {
        if matches!(error, AppError::Unauthorized) {
            state.limiter.record_failure(client, Instant::now());
            return ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "token_signs_nobody_in",
                tr!("this token signs nobody in; it is not known here, or it works no more"),
            );
        }
        error.into()
    })?;
    let cookie = session_cookie(opened.secret.expose()).ok_or_else(ApiError::internal)?;
    let answer = SessionAnswer {
        member: opened.actor.member,
    };
    let mut response = reply(StatusCode::OK, &answer);
    response.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(response)
}
