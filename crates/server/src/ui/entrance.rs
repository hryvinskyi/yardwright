//! What the pages that let somebody in with a link share: joining a project ([`super::join`]) and signing
//! in with a ticket ([`super::enter`]).
//!
//! The secret of such a link stands behind its `#`, which a browser sends to no server: the page's script
//! reads it there and sends it in the body of what it asks, and neither the log nor an answer repeats
//! it. As no session protects these requests, the page does, the way the sign-in form does: rendering
//! it sets a one-hour cookie holding a fresh secret and prints the same secret in the page, and a
//! request is read only when it carries both.
//!
//! Every link that lets nobody in spends from the address's allowance of failed sign-ins, as a token that
//! is refused does. The allowance is asked before the link is looked at.

use std::convert::Infallible;
use std::marker::PhantomData;
use std::net::IpAddr;
use std::time::Instant;

use askama::Template;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use yw_app::AppError;
use yw_app::error::{MembershipRefused, SignInRefused};
use yw_app::records::InProject;
use yw_app::use_cases::MeView;
use yw_domain::colour::Colour;
use yw_domain::handle::Handle;
use yw_domain::ids::MemberId;
use yw_domain::project::{ProjectLook, ProjectName, ProjectSlug};

use crate::error::ApiError;
use crate::http::AppState;
use crate::rate_limit::retry_after_secs;
use crate::ui::api::FORM_TOKEN_HEADER;
use crate::ui::cookies;
use crate::ui::look::Look;
use crate::ui::render::html;
use crate::ui::session::{SESSION_COOKIE, same_text};

/// How long such a page can be used once it is opened, in seconds.
const PAGE_SECS: i64 = 3600;

/// The most bytes a request of such a page may have: a few secrets and names.
pub const BODY_LIMIT: usize = 8 * 1024;

/// A page that lets somebody in with a link.
pub trait Entrance {
    /// The cookie that ties what the page asks to the browser it was opened in.
    const COOKIE: &'static str;
    /// What a person reads whose page is too old to ask anything.
    fn expired() -> &'static str;
}

/// The page, opened in the browser that asked with these headers. `draw` makes it from its form token and
/// how the browser wants the pages drawn. Opening it uses no link up.
pub fn opened<P: Entrance, T: Template>(
    state: &AppState,
    headers: &HeaderMap,
    draw: impl FnOnce(String, Look) -> T,
) -> Response {
    let nonce = state.tokens.generate();
    let page = draw(nonce.expose().to_owned(), Look::of(headers));
    let Ok(cookie) = cookies::set(P::COOKIE, nonce.expose(), PAGE_SECS) else {
        return ApiError::internal().into_response();
    };
    let mut response = html(StatusCode::OK, &page);
    response.headers_mut().append(header::SET_COOKIE, cookie);
    response
}

/// That the page `P` opened in this browser sent the request.
pub struct FromPage<P>(PhantomData<P>);

impl<P: Entrance> FromRequestParts<AppState> for FromPage<P> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, ApiError> {
        let issued = cookies::read(&parts.headers, P::COOKIE);
        let sent = parts.headers.get(FORM_TOKEN_HEADER);
        let sent = sent.and_then(|value| value.to_str().ok());
        if matches!((issued, sent), (Some(issued), Some(sent)) if same_text(issued, sent)) {
            return Ok(Self(PhantomData));
        }
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "form_expired",
            P::expired(),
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
pub struct SignedInView {
    /// Their id, by which the pages keep what they typed.
    member: MemberId,
    handle: Handle,
    /// The slug of the project they are a member of.
    project: ProjectSlug,
}

/// The member whose live session a browser has.
pub struct Holder {
    /// Which member it is.
    pub member: InProject<MemberId>,
    /// How they are named to the page.
    pub view: SignedInView,
}

impl HeldSession {
    /// The session's secret, as the cookie carries it.
    pub fn secret(&self) -> Option<&str> {
        self.0.as_deref()
    }

    /// Whose live session it is, if it is one. Its end does not move.
    ///
    /// # Errors
    /// The answer for a store that failed.
    pub async fn holder(&self, state: &AppState) -> Result<Option<Holder>, ApiError> {
        let Some(secret) = &self.0 else {
            return Ok(None);
        };
        let me: MeView = match state.app.resolve_ui_session.look(secret).await {
            Ok(actor) => state.app.me.execute(&actor).await?,
            Err(AppError::Unauthorized) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        Ok(Some(Holder {
            member: InProject {
                project: me.project.id,
                record: me.member.id,
            },
            view: SignedInView {
                member: me.member.id,
                handle: me.member.handle,
                project: me.project.slug,
            },
        }))
    }

    /// Whose live session it is, unless that is who `agreed` names.
    ///
    /// # Errors
    /// As [`Self::holder`].
    pub async fn staying(
        &self,
        state: &AppState,
        agreed: Option<&SignsOut>,
    ) -> Result<Option<Holder>, ApiError> {
        let holder = self.holder(state).await?;
        Ok(holder.filter(|holder| !agreed.is_some_and(|named| named.names(&holder.view))))
    }
}

/// Whom the person agreed to sign out in this browser, as the page named them.
#[derive(Deserialize)]
pub struct SignsOut {
    handle: String,
    /// The slug of the project they are a member of.
    project: String,
}

impl SignsOut {
    fn names(&self, who: &SignedInView) -> bool {
        self.handle == who.handle.as_str() && self.project == who.project.as_str()
    }
}

/// The project a link leads into.
#[derive(Serialize)]
pub struct ProjectView {
    slug: ProjectSlug,
    name: Option<ProjectName>,
    colour: Colour,
}

impl ProjectView {
    /// The project of this slug, which looks so.
    pub fn new(slug: ProjectSlug, look: ProjectLook) -> Self {
        Self {
            slug,
            name: look.name,
            colour: look.colour,
        }
    }
}

/// What a use of a link comes to; an error when `client` may not try one now. A link that lets nobody in
/// spends from its allowance.
///
/// # Errors
/// `too_many_attempts` (`429`) while the address has none left.
pub async fn tried<T>(
    state: &AppState,
    client: IpAddr,
    using: impl Future<Output = Result<T, AppError>>,
) -> Result<Result<T, AppError>, ApiError> {
    state
        .limiter
        .admit(client, Instant::now())
        .map_err(|wait| ApiError::too_many_attempts(retry_after_secs(wait)))?;
    let used = using.await;
    if matches!(
        used,
        Err(AppError::Membership(MembershipRefused::InvitationGone)
            | AppError::SignIn(SignInRefused::TicketGone))
    ) {
        state.limiter.record_failure(client, Instant::now());
    }
    Ok(used)
}

/// The answer to whoever would sign out somebody that stays signed in, naming them; any other failure
/// as it is answered elsewhere.
pub fn refusal(error: AppError, staying: Option<Holder>) -> ApiError {
    let asks = matches!(error, AppError::SignIn(SignInRefused::SignedInAlready));
    let answer = ApiError::from(error);
    match staying {
        Some(Holder { view, .. }) if asks => answer.with_detail("signed_in", view),
        Some(_) | None => answer,
    }
}
