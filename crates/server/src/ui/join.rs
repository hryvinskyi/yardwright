//! `GET /ui/join`, `POST /ui/api/join/look` and `POST /ui/api/join`: joining a project with the link
//! of an invitation, for somebody who has no session yet ([`super::entrance`] says how such a page is
//! protected). Every link that lets nobody join is answered alike, whatever became of it.

use askama::Template;
use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::token::SecretToken;
use yw_app::use_cases::{Inviter, JoinInput, ShownInvitation};
use yw_domain::handle::Handle;
use yw_domain::member::{DisplayName, PersonRole};

use crate::auth::ClientAddress;
use crate::error::ApiError;
use crate::fields::{parse_required, required};
use crate::http::AppState;
use crate::ui::assets::BUNDLE_HASH;
use crate::ui::entrance::{
    self, Entrance, FromPage, HeldSession, ProjectView, SignedInView, SignsOut, tried,
};
use crate::ui::look::Look;
use crate::ui::session::session_cookie;
use crate::views::{MemberView, reply};

/// The cookie that ties what the joining page asks to the browser it was opened in.
pub const JOIN_COOKIE: &str = "yw_join";

/// The page that joins.
pub struct Joining;

impl Entrance for Joining {
    const COOKIE: &'static str = JOIN_COOKIE;

    fn expired() -> &'static str {
        tr!(
            "this page was opened too long ago, or the link was opened again in this browser since; open the link of the invitation again"
        )
    }
}

#[derive(Template)]
#[template(path = "join.html")]
struct JoinPage {
    assets: &'static str,
    form_token: String,
    /// Whether members can sign in by mail here.
    offers_mail: bool,
    look: Look,
}

/// `GET /ui/join`: the page, the same for every link.
pub async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    entrance::opened::<Joining, _>(&state, &headers, |form_token, look| JoinPage {
        assets: BUNDLE_HASH,
        form_token,
        offers_mail: state.app.sign_in_by_mail.is_offered(),
        look,
    })
}

/// The body of `POST /ui/api/join/look`.
#[derive(Deserialize)]
pub struct LookBody {
    secret: Option<String>,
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
    by: InviterView,
    role: PersonRole,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    expires_at: OffsetDateTime,
    /// Whom the browser is signed in as; `null` when nobody is.
    signed_in: Option<SignedInView>,
}

impl ShownAnswer {
    fn of(shown: ShownInvitation, signed_in: Option<SignedInView>) -> Self {
        let Inviter { handle, name } = shown.by;
        Self {
            project: ProjectView::new(shown.project, shown.look),
            by: InviterView { handle, name },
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
    _: FromPage<Joining>,
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    held: HeldSession,
    body: Result<Json<LookBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body.map_err(|refused| ApiError::unread_body(&refused))?;
    let secret = required("secret", body.secret)?;
    let shown = tried(&state, client, state.app.join_project.look(&secret)).await??;
    let signed_in = held.holder(&state).await?.map(|holder| holder.view);
    Ok(reply(StatusCode::OK, &ShownAnswer::of(shown, signed_in)))
}

/// The body of `POST /ui/api/join`.
#[derive(Deserialize)]
pub struct JoinBody {
    secret: Option<String>,
    handle: Option<String>,
    display_name: Option<String>,
    /// A secret of the page, in the shape of a token: the same request sent again with it, because its
    /// answer was lost, answers a new token of the same member.
    key: Option<String>,
    signs_out: Option<SignsOut>,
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
/// As [`look`]; `invalid_request` for a missing or invalid field; `signed_in_already` (`409`), with
/// `signed_in` as [`look`] answers it, in a browser where somebody is signed in whom `signs_out` does not
/// name; `handle_taken` (`409`).
pub async fn join(
    _: FromPage<Joining>,
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    held: HeldSession,
    body: Result<Json<JoinBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body.map_err(|refused| ApiError::unread_body(&refused))?;
    let secret = required("secret", body.secret)?;
    let staying = held.staying(&state, body.signs_out.as_ref()).await?;
    let input = JoinInput {
        handle: parse_required("handle", body.handle.as_deref(), Handle::parse)?,
        display_name: parse_required(
            "display_name",
            body.display_name.as_deref(),
            DisplayName::parse,
        )?,
        key: parse_required("key", body.key.as_deref(), SecretToken::parse)?,
        stays_signed_in: staying.as_ref().map(|holder| holder.member.clone()),
    };
    let joining = state.app.join_project.join(&secret, input);
    let joined = tried(&state, client, joining)
        .await?
        .map_err(|error| entrance::refusal(error, staying))?;
    let session = signed_in(&state, &joined.token, &held).await;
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
async fn signed_in(
    state: &AppState,
    token: &SecretToken,
    held: &HeldSession,
) -> Option<HeaderValue> {
    let opening = state
        .app
        .open_ui_session
        .execute(token.expose(), held.secret());
    match opening.await {
        Ok(opened) => session_cookie(opened.secret.expose()),
        Err(error) => {
            tracing::warn!(%error, "no session was opened for a member who joined");
            None
        }
    }
}
