//! The browser pages for people: sign-in with a token; the frame every screen is drawn in — a
//! rail with the screens, the people, the slots and the worktrees held — around Now, Kanban,
//! Agents, Questions, Claims, Queue, Areas, Candidates and Inbox (the last five with inspectors), the search
//! and the page of one item; the forms a page posts; the event stream over the session cookie;
//! the door to the API for the scripts of a signed-in page; and the static bundle.
//!
//! The routes:
//!
//! - `GET /ui/login`, `POST /ui/login`, `POST /ui/logout`: signing in with a token, which leads back
//!   to the page `next` names, and out again;
//! - `GET /ui/join`, `POST /ui/api/join/look` and `POST /ui/api/join`: joining a project with the link
//!   of an invitation ([`join`]);
//! - `GET /ui/enter`, `POST /ui/api/enter/look` and `POST /ui/api/enter`: signing in with the link that
//!   a terminal makes ([`enter`]);
//! - `GET /ui/` (Now; `GET /ui` answers `308` to it), `GET /ui/claims`, `GET /ui/claims/{item}`,
//!   `GET /ui/queue`, `GET /ui/queue/{item}`, `GET /ui/areas`, `GET /ui/areas/{repo}:{area}`,
//!   `GET /ui/candidates`, `GET /ui/candidates/{number}`, `GET /ui/inbox`, `GET /ui/inbox/{thread}` and
//!   `GET /ui/search`: the screens, and the object each selects in its inspector;
//! - `POST /ui/candidates/{number}/approve`, `…/decline`, `…/withdraw` and `…/give-up`: what the member
//!   decides on a candidate that was proposed;
//! - `GET /ui/kanban` and `GET /ui/kanban/items/{item}`: the board, and an item's window over it,
//!   with `…/runs/{run}` and `…/runs/{run}/agents/{helper}` for what a run and a helper of it did,
//!   `…/runs/{run}/sessions/{session}` and `…/sessions/{session}/agents/{helper}` for what they did in
//!   one session of the run, `…/runs/{run}/changes` for what it changed, with `…/changes/{file}` for
//!   one file of it, and `…/runs/{run}/output` for what its programs printed, with
//!   `…/output/{number}` for one of them;
//! - `GET /ui/agents`: the agents at work, in their office, and the list of their runs;
//! - `GET /ui/project`: the project: who is in it, how it looks, the invitations into it and its end;
//! - `POST /ui/project/keep`: taking its deletion back, from the notice on every page;
//! - `GET /ui/settings`: who the viewer is for the project, how the pages look and what calls them in
//!   their browser, and what their machines are set to;
//! - `/ui/api/…`: what the board's script reads, and the changes a person makes to an item from it,
//!   by the handlers of the same routes under `/v1`, and what they ask of a machine of theirs that
//!   listens ([`api`]);
//! - `GET /ui/questions` and `POST /ui/questions/{item}/{run}/{turn}/answer`: questions awaiting
//!   the member and the answer to one turn;
//! - `POST /ui/questions/alerts/{kind}`: opt into or out of alerts on a confirmed channel;
//! - `GET /ui/items/{item}`: one item, read-only, with its history;
//! - `POST /ui/threads/{thread}/messages` and `POST /ui/threads/{thread}/messages/{message}/ack`:
//!   a reply to a conversation and an acknowledgement of one of its messages;
//! - `POST /ui/items/{item}/takeover`: taking over a silent claim;
//! - `GET /ui/events/stream` and `GET /ui/session`: the event stream and the check that the
//!   session still stands;
//! - `GET /ui/static/{hash}/{name}`: the stylesheet, the scripts and the fonts;
//! - `GET /ui/board`, `GET /ui/threads` and `GET /ui/threads/{thread}`: addresses people kept from
//!   earlier pages, answered `308` to Claims (the member the board was narrowed to, `member`, kept
//!   as `who`), to Inbox, and to that conversation in Inbox.
//!
//! Pages are rendered on the server from the templates, which hold every word a page shows; the
//! scripts only enhance them. Kanban and Agents alone are drawn by their scripts, from the JSON
//! the door answers; without scripts they lead to the screens that show the same. So is the card on Now
//! that leads a new member to their first run, which is not there without them. Every answer
//! carries a content security policy that allows nothing but this service's own scripts, styles,
//! fonts and connections, so no inline script, style or handler runs. Every form posts a token
//! of the session it was rendered for, and the session cookie is `SameSite=Strict`. Every text a
//! person or an agent wrote is escaped by the templates.

// Its macros are used by the modules after it.
#[macro_use]
pub(crate) mod language;

mod agents;
mod api;
mod areas;
mod assets;
mod candidates;
mod claims;
mod conversation;
mod cookies;
mod counted;
mod enter;
mod entrance;
pub mod files;
mod first_steps;
mod help;
mod inbox;
mod item;
mod join;
mod kanban;
mod links;
mod live;
mod look;
mod markdown;
mod matching;
mod moments;
mod news;
mod notice;
mod now;
mod project;
mod questions;
mod queue;
mod release_news;
mod render;
mod return_to;
mod run_control;
mod run_feed;
mod run_list;
mod run_marks;
mod screen;
mod search;
mod session;
mod settings;
mod shell;
mod sign_in;
mod slots;
mod takeover;
mod text_query;
mod threads;
mod web_session;
mod zone;

use axum::Router;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Path, Query};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::http::AppState;
use crate::percent::query_value;

pub use api::{FORM_TOKEN_HEADER, PAGE_MEMBER_HEADER};
pub use assets::BUNDLE_HASH;
pub use enter::ENTER_COOKIE;
pub use join::JOIN_COOKIE;
pub use language::{LANGUAGE_COOKIE, LANGUAGE_HEADER};
pub use look::{RAIL_COOKIE, THEME_COOKIE};
pub use session::SESSION_COOKIE;
pub use sign_in::LOGIN_COOKIE;
pub use zone::ZONE_COOKIE;

pub(crate) use session::UiSession;

/// The content security policy of every page answer.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";

/// The routes of the pages, with the headers every answer of theirs carries.
pub fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/ui", get(to_now))
        .route("/ui/", get(now::page))
        .route("/ui/kanban", get(kanban::page))
        .route("/ui/kanban/items/{id}", get(kanban::inspect))
        .route("/ui/kanban/items/{id}/runs/{run}", get(kanban::run))
        .route(
            "/ui/kanban/items/{id}/runs/{run}/agents/{helper}",
            get(kanban::run),
        )
        .route(
            "/ui/kanban/items/{id}/runs/{run}/sessions/{session}",
            get(kanban::run),
        )
        .route(
            "/ui/kanban/items/{id}/runs/{run}/sessions/{session}/agents/{helper}",
            get(kanban::run),
        )
        .route("/ui/kanban/items/{id}/runs/{run}/changes", get(kanban::run))
        .route(
            "/ui/kanban/items/{id}/runs/{run}/changes/{file}",
            get(kanban::run),
        )
        .route("/ui/kanban/items/{id}/runs/{run}/output", get(kanban::run))
        .route(
            "/ui/kanban/items/{id}/runs/{run}/output/{number}",
            get(kanban::run),
        )
        .route("/ui/agents", get(agents::page))
        .route("/ui/project", get(project::page))
        .route("/ui/project/keep", post(project::keep))
        .route("/ui/settings", get(settings::page))
        .route("/ui/new", get(release_news::page))
        .route("/ui/help", get(help::contents))
        .route("/ui/help/{name}", get(help::page))
        .route("/ui/claims", get(claims::list))
        .route("/ui/claims/{item}", get(claims::inspect))
        .route("/ui/items/{id}", get(item::page))
        .route("/ui/queue", get(queue::list))
        .route("/ui/queue/{item}", get(queue::inspect))
        .route("/ui/areas", get(areas::list))
        .route("/ui/areas/{area}", get(areas::inspect))
        .route("/ui/candidates", get(candidates::list))
        .route("/ui/candidates/{number}", get(candidates::inspect))
        .route("/ui/candidates/{number}/approve", post(candidates::approve))
        .route("/ui/candidates/{number}/decline", post(candidates::decline))
        .route(
            "/ui/candidates/{number}/withdraw",
            post(candidates::withdraw),
        )
        .route("/ui/candidates/{number}/give-up", post(candidates::give_up))
        .route("/ui/inbox", get(inbox::list))
        .route("/ui/inbox/{thread}", get(inbox::inspect))
        .route("/ui/inbox/read", post(inbox::read::read))
        .route("/ui/news/read", post(news::read))
        .route("/ui/questions", get(questions::page))
        .route("/ui/questions/alerts/{kind}", post(questions::preference))
        .route(
            "/ui/questions/{item}/{run}/{turn}/answer",
            post(questions::answer),
        )
        .route("/ui/search", get(search::page))
        .route("/ui/login", get(sign_in::form).post(sign_in::sign_in))
        .route("/ui/logout", post(sign_in::sign_out))
        .route("/ui/join", get(join::page))
        .route("/ui/enter", get(enter::page))
        .merge(
            Router::new()
                .route("/ui/api/join/look", post(join::look))
                .route("/ui/api/join", post(join::join))
                .route("/ui/api/enter/look", post(enter::look))
                .route("/ui/api/enter", post(enter::enter))
                .route_layer(DefaultBodyLimit::max(entrance::BODY_LIMIT)),
        )
        .route("/ui/board", get(board_to_claims))
        .route("/ui/threads", get(to_inbox))
        .route("/ui/threads/{id}", get(thread_to_inbox))
        .route("/ui/threads/{id}/messages", post(threads::reply))
        .route(
            "/ui/threads/{id}/messages/{message}/ack",
            post(threads::ack),
        )
        .route("/ui/items/{id}/takeover", post(takeover::take_over))
        .route("/ui/events/stream", get(live::stream))
        .route("/ui/session", get(live::session))
        .route("/ui/static/{hash}/{name}", get(assets::file))
        .merge(api::routes(state))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CONTENT_SECURITY_POLICY),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
}

/// `GET /ui`: Now lives at `/ui/`.
async fn to_now() -> Redirect {
    Redirect::permanent("/ui/")
}

/// The part of an old board address's query that Claims still reads.
#[derive(Debug, Deserialize)]
struct BoardQuery {
    member: Option<String>,
}

/// `GET /ui/board`: Claims shows what the board showed. A board narrowed to one member opens Claims
/// narrowed to that holder; the board's other filters have no counterpart and are dropped, and so
/// is a query that does not read.
async fn board_to_claims(query: Result<Query<BoardQuery>, QueryRejection>) -> Redirect {
    let member = query.ok().and_then(|Query(query)| query.member);
    Redirect::permanent(&claims_address(member.as_deref()))
}

/// The address of Claims, narrowed to `member` when one is named.
fn claims_address(member: Option<&str>) -> String {
    match member.filter(|member| !member.is_empty()) {
        Some(member) => format!("/ui/claims?who={}", query_value(member)),
        None => "/ui/claims".to_owned(),
    }
}

/// `GET /ui/threads`: the conversations are in Inbox.
async fn to_inbox() -> Redirect {
    Redirect::permanent("/ui/inbox")
}

/// `GET /ui/threads/{id}`: the conversation in Inbox. The segment is passed on as received, encoded
/// again, so Inbox decides whether it names a conversation; a segment that does not decode leads to
/// Inbox itself.
async fn thread_to_inbox(path: Result<Path<String>, PathRejection>) -> Redirect {
    match path {
        Ok(Path(segment)) => Redirect::permanent(&inbox_address(&segment)),
        Err(_) => Redirect::permanent("/ui/inbox"),
    }
}

/// The address in Inbox of the conversation a decoded path segment names, with every byte outside
/// the unreserved set encoded: no segment can make it a header no answer may carry, an address of
/// another site, or another path of this service. A dot segment, which a browser resolves to the
/// address above it, names no conversation and leads to Inbox itself.
fn inbox_address(segment: &str) -> String {
    if matches!(segment, "" | "." | "..") {
        return "/ui/inbox".to_owned();
    }
    format!("/ui/inbox/{}", query_value(segment))
}

/// A page answer of a signed-in browser, carrying the session cookie again so that the browser keeps
/// it as long as the server's sliding expiry does.
fn signed_page(session: &UiSession, response: impl IntoResponse) -> Response {
    let mut response = response.into_response();
    if let Some(cookie) = session.cookie() {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_conversation_address_leads_to_the_same_segment_in_inbox_encoded_again() {
        assert_eq!(inbox_address("7"), "/ui/inbox/7");
        assert_eq!(inbox_address("a\r\nb"), "/ui/inbox/a%0D%0Ab");
        assert_eq!(
            inbox_address("//example.com"),
            "/ui/inbox/%2F%2Fexample.com"
        );
        assert_eq!(inbox_address("../claims"), "/ui/inbox/..%2Fclaims");
        for dots in ["", ".", ".."] {
            assert_eq!(inbox_address(dots), "/ui/inbox", "{dots:?}");
        }
    }

    #[test]
    fn an_old_board_address_keeps_only_its_member_as_the_holder_claims_shows() {
        assert_eq!(claims_address(None), "/ui/claims");
        assert_eq!(claims_address(Some("")), "/ui/claims");
        assert_eq!(claims_address(Some("bob")), "/ui/claims?who=bob");
        assert_eq!(
            claims_address(Some("b&o b\r\n")),
            "/ui/claims?who=b%26o%20b%0D%0A"
        );
    }
}
