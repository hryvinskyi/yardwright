//! `GET /ui/enter`, `POST /ui/api/enter/look` and `POST /ui/api/enter`: signing a browser in with a link,
//! one that `yw open` makes or one sent to a member's mail address ([`super::entrance`] says how such a page
//! is protected). The ticket of the link stands in for a token. Every ticket that signs nobody in is
//! answered alike, whatever became of it.
//!
//! Nobody is signed in by opening the page alone: a link somebody else made would have the person work,
//! unaware, as the member who made it. So the page names whom the link signs in and waits for the person's
//! word. Where the link came from is told by the server: its address could say anything.

use askama::Template;
use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::use_cases::{Chosen, LetIn, LinkSource};
use yw_domain::handle::Handle;
use yw_domain::ids::MemberId;
use yw_domain::member::DisplayName;
use yw_domain::project::ProjectSlug;

use crate::auth::ClientAddress;
use crate::error::ApiError;
use crate::fields::required;
use crate::http::AppState;
use crate::ui::assets::BUNDLE_HASH;
use crate::ui::entrance::{
    self, Entrance, FromPage, HeldSession, ProjectView, SignedInView, SignsOut, tried,
};
use crate::ui::look::Look;
use crate::ui::return_to::signed_in_address;
use crate::ui::session::session_cookie;
use crate::views::reply;

/// The cookie that ties what the page of a ticket asks to the browser it was opened in.
pub const ENTER_COOKIE: &str = "yw_enter";

/// The page that signs in with a ticket.
pub struct Entering;

impl Entrance for Entering {
    const COOKIE: &'static str = ENTER_COOKIE;

    fn expired() -> &'static str {
        tr!(
            "this page was opened too long ago, or another link was opened in this browser since; open the link again, or ask for another one"
        )
    }
}

#[derive(Template)]
#[template(path = "enter.html")]
struct EnterPage {
    assets: &'static str,
    form_token: String,
    look: Look,
    /// How the address says that its link came. It chooses no more than where another link is to be had.
    by: &'static str,
    /// Where the page leads once the browser is signed in.
    next: String,
}

/// The parts of the page's address that say where it leads and how its link came.
#[derive(Default, Deserialize)]
pub struct EnterQuery {
    next: Option<String>,
    by: Option<String>,
}

/// How the pages call where a link came from.
const fn source_name(source: LinkSource) -> &'static str {
    match source {
        LinkSource::Terminal => "terminal",
        LinkSource::Mail => "mail",
    }
}

/// `GET /ui/enter`: the page, the same for every ticket. It leads to the page `next` names, or to Now
/// (`/ui/`) when it names none a person can come to.
pub async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<EnterQuery>, QueryRejection>,
) -> Response {
    let Query(EnterQuery { next, by }) = query.unwrap_or_default();
    let mailed = source_name(LinkSource::Mail);
    let source = if by.as_deref() == Some(mailed) {
        LinkSource::Mail
    } else {
        LinkSource::Terminal
    };
    entrance::opened::<Entering, _>(&state, &headers, |form_token, look| EnterPage {
        assets: BUNDLE_HASH,
        form_token,
        look,
        by: source_name(source),
        next: signed_in_address(next.as_deref()),
    })
}

/// The body of `POST /ui/api/enter/look`.
#[derive(Deserialize)]
pub struct LookBody {
    ticket: Option<String>,
}

/// Whom a ticket signs in, of whom the person chooses who they are.
#[derive(Serialize)]
struct ShownMember {
    member: MemberId,
    handle: Handle,
    name: DisplayName,
    project: ProjectView,
}

/// What a ticket does, and whom the browser is signed in as; `null` when nobody is.
#[derive(Serialize)]
struct ShownAnswer {
    /// `terminal` or `mail`: where its link came from.
    by: &'static str,
    members: Vec<ShownMember>,
    signed_in: Option<SignedInView>,
}

/// `POST /ui/api/enter/look`: whom `ticket` signs in, and whom this browser is signed in as. It uses
/// nothing up.
///
/// # Errors
/// `form_expired` (`403`) unless the page of this browser asks; `too_many_attempts`; `ticket_gone`
/// (`404`) for every ticket that signs nobody in.
pub async fn look(
    _: FromPage<Entering>,
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    held: HeldSession,
    body: Result<Json<LookBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body.map_err(|refused| ApiError::unread_body(&refused))?;
    let ticket = required("ticket", body.ticket)?;
    let LetIn { by, members } =
        tried(&state, client, state.app.sign_in_tickets.look(&ticket)).await??;
    let mut shown = Vec::with_capacity(members.len());
    for who in &members {
        let me = state.app.me.execute(who).await?;
        shown.push(ShownMember {
            member: me.member.id,
            handle: me.member.handle,
            name: me.member.display_name,
            project: ProjectView::new(me.project.slug, me.project.look),
        });
    }
    let answer = ShownAnswer {
        by: source_name(by),
        members: shown,
        signed_in: held.holder(&state).await?.map(|holder| holder.view),
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The body of `POST /ui/api/enter`.
#[derive(Deserialize)]
pub struct EnterBody {
    ticket: Option<String>,
    member: Option<MemberId>,
    project: Option<ProjectSlug>,
    signs_out: Option<SignsOut>,
}

/// Who the browser is signed in as from now on.
#[derive(Serialize)]
struct EnteredAnswer {
    member: MemberId,
}

/// `POST /ui/api/enter`: signs the browser in as `member` of `project`, whom [`look`] showed for `ticket`.
/// The ticket signs nobody in again.
///
/// # Errors
/// As [`look`], also for a member whom the ticket signs in no longer, which leaves it as it is;
/// `signed_in_already` (`409`), with `signed_in` as [`look`] answers it, in a browser where
/// another member is signed in whom `signs_out` does not name.
pub async fn enter(
    _: FromPage<Entering>,
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    held: HeldSession,
    body: Result<Json<EnterBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body.map_err(|refused| ApiError::unread_body(&refused))?;
    let ticket = required("ticket", body.ticket)?;
    let chosen = Chosen {
        member: required("member", body.member)?,
        project: required("project", body.project)?,
    };
    let staying = held.staying(&state, body.signs_out.as_ref()).await?;
    let stays = staying.as_ref().map(|holder| holder.member.clone());
    let entering = state
        .app
        .sign_in_tickets
        .exchange(&ticket, &chosen, held.secret(), stays);
    let opened = tried(&state, client, entering)
        .await?
        .map_err(|error| entrance::refusal(error, staying))?;
    let cookie = session_cookie(opened.secret.expose()).ok_or_else(ApiError::internal)?;
    let answer = EnteredAnswer {
        member: opened.actor.member,
    };
    let mut response = reply(StatusCode::OK, &answer);
    response.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(response)
}
