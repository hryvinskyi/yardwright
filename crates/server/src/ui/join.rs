//! `GET /ui/join`, `POST /ui/api/join/look` and `POST /ui/api/join`: joining a project with the link
//! of an invitation, for somebody who has no session yet.
//!
//! The secret of the link stands behind its `#`, which a browser sends to no server: the page's script
//! reads it there and sends it in the body of what it asks, and neither the log nor an answer repeats
//! it. As no session protects these requests, the page does, the way the sign-in form does: rendering
//! it sets a one-hour cookie holding a fresh secret and prints the same secret in the page, and a
//! request is read only when it carries both.
//!
//! Every link that lets nobody join is answered alike, whatever became of it, and spends from the
//! address's allowance of failed sign-ins, as a token that is refused does. The allowance is asked
//! before the link is looked at.

use std::convert::Infallible;
use std::net::IpAddr;
use std::time::Instant;

use askama::Template;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::AppError;
use yw_app::error::MembershipRefused;
use yw_app::token::SecretToken;
use yw_app::use_cases::{Inviter, JoinInput, ShownInvitation, UI_SESSION_LIFETIME};
use yw_domain::colour::Colour;
use yw_domain::handle::Handle;
use yw_domain::member::{DisplayName, PersonRole};
use yw_domain::project::{ProjectName, ProjectSlug};

use crate::auth::ClientAddress;
use crate::error::ApiError;
use crate::fields::{NewMemberFields, parse_required, required};
use crate::http::AppState;
use crate::rate_limit::retry_after_secs;
use crate::ui::api::FORM_TOKEN_HEADER;
use crate::ui::assets::BUNDLE_HASH;
use crate::ui::cookies;
use crate::ui::look::Look;
use crate::ui::render::html;
use crate::ui::session::{SESSION_COOKIE, same_text};
use crate::views::{MemberView, reply};

/// The cookie that ties what the joining page asks to the browser it was opened in.
pub const JOIN_COOKIE: &str = "yw_join";

/// How long the page can be used once it is opened, in seconds.
const JOIN_PAGE_SECS: i64 = 3600;

/// The most bytes a request of the page may have: a secret, a key, a handle, a name and a login.
pub const JOIN_BODY_LIMIT: usize = 8 * 1024;

#[derive(Template)]
#[template(path = "join.html")]
struct JoinPage {
    assets: &'static str,
    form_token: String,
    look: Look,
}

/// `GET /ui/join`: the page, the same for every link. Opening it uses no link up.
pub async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let nonce = state.tokens.generate();
    let page = JoinPage {
        assets: BUNDLE_HASH,
        form_token: nonce.expose().to_owned(),
        look: Look::of(&headers),
    };
    let Ok(cookie) = cookies::set(JOIN_COOKIE, nonce.expose(), JOIN_PAGE_SECS) else {
        return ApiError::internal().into_response();
    };
    let mut response = html(StatusCode::OK, &page);
    response.headers_mut().append(header::SET_COOKIE, cookie);
    response
}

/// That the joining page opened in this browser sent the request.
pub struct FromPage;

impl FromRequestParts<AppState> for FromPage {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, ApiError> {
        let issued = cookies::read(&parts.headers, JOIN_COOKIE);
        let sent = parts.headers.get(FORM_TOKEN_HEADER);
        let sent = sent.and_then(|value| value.to_str().ok());
        if matches!((issued, sent), (Some(issued), Some(sent)) if same_text(issued, sent)) {
            return Ok(Self);
        }
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "form_expired",
            "this page was opened too long ago, or the link was opened again in this browser since; open the link of the invitation again",
        ))
    }
}

/// The session cookie a request carries, if it carries one.
pub struct HeldSession(Option<String>);

impl FromRequestParts<AppState> for HeldSession {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, Infallible> {
        let held = cookies::read(&parts.headers, SESSION_COOKIE);
        Ok(Self(held.map(ToOwned::to_owned)))
    }
}

/// Who a browser is signed in as.
#[derive(Serialize)]
struct SignedInView {
    handle: Handle,
    /// The slug of the project they are a member of.
    project: ProjectSlug,
}

impl HeldSession {
    /// Whose live session it is, if it is one. Its end does not move.
    async fn holder(&self, state: &AppState) -> Result<Option<SignedInView>, ApiError> {
        let Some(secret) = &self.0 else {
            return Ok(None);
        };
        let me = match state.app.resolve_ui_session.look(secret).await {
            Ok(actor) => state.app.me.execute(&actor).await?,
            Err(AppError::Unauthorized) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        Ok(Some(SignedInView {
            handle: me.member.handle,
            project: me.project.slug,
        }))
    }
}

/// What a use of a link comes to, as long as `client` may try one: a link that lets nobody join spends
/// from its allowance.
async fn tried<T>(
    state: &AppState,
    client: IpAddr,
    using: impl Future<Output = Result<T, AppError>>,
) -> Result<T, ApiError> {
    state
        .limiter
        .admit(client, Instant::now())
        .map_err(|wait| ApiError::too_many_attempts(retry_after_secs(wait)))?;
    using.await.map_err(|error| {
        if matches!(
            error,
            AppError::Membership(MembershipRefused::InvitationGone)
        ) {
            state.limiter.record_failure(client, Instant::now());
        }
        error.into()
    })
}

/// The body of `POST /ui/api/join/look`.
#[derive(Deserialize)]
pub struct LookBody {
    secret: Option<String>,
}

/// The project an invitation leads into.
#[derive(Serialize)]
struct ProjectView {
    slug: ProjectSlug,
    name: Option<ProjectName>,
    colour: Colour,
}

/// Who invites.
#[derive(Serialize)]
struct InviterView {
    handle: Handle,
    name: DisplayName,
}

#[derive(Serialize)]
struct ShownAnswer {
    project: ProjectView,
    /// `null` for the service's operator.
    by: Option<InviterView>,
    role: PersonRole,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    expires_at: OffsetDateTime,
    /// Whom the browser is signed in as; `null` when nobody is.
    signed_in: Option<SignedInView>,
}

impl ShownAnswer {
    fn of(shown: ShownInvitation, signed_in: Option<SignedInView>) -> Self {
        Self {
            project: ProjectView {
                slug: shown.project,
                name: shown.look.name,
                colour: shown.look.colour,
            },
            by: shown
                .by
                .map(|Inviter { handle, name }| InviterView { handle, name }),
            role: shown.role,
            expires_at: shown.expires_at,
            signed_in,
        }
    }
}

/// `POST /ui/api/join/look`: what the invitation of `secret` leads into, and whom this browser is
/// signed in as. It changes nothing.
///
/// # Errors
/// `form_expired` (`403`) unless the page of this browser asks; `too_many_attempts`;
/// `invitation_gone` (`404`) for every link that lets nobody join; `project_moved` and `project_ends`
/// (`409`) for a project that takes no changes.
pub async fn look(
    FromPage: FromPage,
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    held: HeldSession,
    body: Result<Json<LookBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body.map_err(|refused| ApiError::unread_body(&refused))?;
    let secret = required("secret", body.secret)?;
    let shown = tried(&state, client, state.app.join_project.look(&secret)).await?;
    let signed_in = held.holder(&state).await?;
    Ok(reply(StatusCode::OK, &ShownAnswer::of(shown, signed_in)))
}

/// The body of `POST /ui/api/join`.
#[derive(Deserialize)]
pub struct JoinBody {
    secret: Option<String>,
    handle: Option<String>,
    display_name: Option<String>,
    external_login: Option<String>,
    /// A secret of the page, in the shape of a token: the same request sent again with it, because its
    /// answer was lost, answers a new token of the same member.
    key: Option<String>,
    /// That the person agreed to give up the session the browser has.
    replaces_session: Option<bool>,
}

/// Somebody who joined, with the token just issued to them. The token is shown in this answer only; the
/// service keeps its hash.
#[derive(Serialize)]
struct JoinedAnswer {
    member: MemberView,
    token: String,
    /// Whether the answer signs the browser in too.
    is_signed_in: bool,
}

/// `POST /ui/api/join`: makes the person a member with the invitation of `secret`, which nobody joins
/// with again, and signs the browser in. Answers `201` with the member and their token.
///
/// The cookie of the page stays: a person whose answer was lost sends the same request again.
///
/// # Errors
/// As [`look`]; `invalid_request` for a missing or invalid field; `signed_in_already` (`409`) in a
/// browser with a live session, unless `replaces_session` says that it may go; `handle_taken` and
/// `login_taken` (`409`).
pub async fn join(
    FromPage: FromPage,
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    held: HeldSession,
    body: Result<Json<JoinBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body.map_err(|refused| ApiError::unread_body(&refused))?;
    let secret = required("secret", body.secret)?;
    let member = NewMemberFields {
        handle: body.handle.as_deref(),
        display_name: body.display_name.as_deref(),
        external_login: body.external_login.as_deref(),
    };
    let input = JoinInput {
        member: member.read()?,
        key: parse_required("key", body.key.as_deref(), SecretToken::parse)?,
    };
    let replaces = body.replaces_session.unwrap_or_default();
    if !replaces && held.holder(&state).await?.is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "signed_in_already",
            "this browser is signed in already, and joining would sign it out; agree to that first, or open the link in another browser",
        ));
    }
    let joined = tried(&state, client, state.app.join_project.join(&secret, input)).await?;
    let session = session_cookie(&state, &joined.token, &held).await;
    let answer = JoinedAnswer {
        member: MemberView::of(&joined.member),
        token: joined.token.expose().to_owned(),
        is_signed_in: session.is_some(),
    };
    let mut response = reply(StatusCode::CREATED, &answer);
    if let Some(cookie) = session {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(response)
}

/// The cookie of a session opened with `token` in place of the one held. Whoever joined is a member
/// also when no session opens: they sign in with their token.
async fn session_cookie(
    state: &AppState,
    token: &SecretToken,
    held: &HeldSession,
) -> Option<HeaderValue> {
    let opening = state
        .app
        .open_ui_session
        .execute(token.expose(), held.0.as_deref());
    match opening.await {
        Ok(opened) => cookies::set(
            SESSION_COOKIE,
            opened.secret.expose(),
            UI_SESSION_LIFETIME.whole_seconds(),
        )
        .ok(),
        Err(error) => {
            tracing::warn!(%error, "no session was opened for a member who joined");
            None
        }
    }
}
