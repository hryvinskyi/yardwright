//! The browser's door to the API: the routes under `/ui/api`, which the scripts of a signed-in page
//! read and change the project through.
//!
//! A change is made by the very handler that makes it under `/v1`, so the two answer alike and one
//! place holds each rule. What differs is who is asking: here it is the member of the browser's
//! session, never a bearer token. A request without a live session is answered `401`, and one that
//! changes anything must carry the session's form token in the [`FORM_TOKEN_HEADER`], which another
//! site can neither read nor send. A read can name the member its page was drawn for in the
//! [`PAGE_MEMBER_HEADER`]: once somebody else signed in with the same browser, it is answered `401`,
//! so nothing of theirs comes to a page that is not their own.
//!
//! A browser goes on as the member of another token through `/ui/api/session`.
//!
//! Four things have no route under `/v1`, because a bearer token lies in files and environments that
//! agents read, so only somebody signed in to the browser may ask for them:
//!
//! - What a member asks of their own machine (`/ui/api/run-orders`, `/ui/api/runs/{run}/asks`,
//!   `/ui/api/run-listeners/{checkout}/asks`). An order has a program run on the member's machine under
//!   their name, an ask has it send what its programs printed, open a tree there or change which
//!   agents its runs work with. What that machine says comes back under `/v1`.
//! - What a member keeps of their runs (`/ui/api/runs`, `/ui/api/runs/{run}`,
//!   `/ui/api/runs/{run}/seen`). An agent could rename its run, put it away or say it was seen.
//! - Letting a link sent by mail sign a browser in as the member (`/ui/api/me/mail`). An agent could have
//!   its own mailbox let it in for good.
//! - Deleting the project (`/ui/api/project/end`, and `/ui/api/project/ending` with what goes with it).
//!   Taking the deletion back is behind both doors.
//!
//! The door opens what a person does with a work item and its runs, with the project's labels, with
//! the news of the items they follow, with the texts they save for themself and with the project's items
//! as one file, and under `/ui/api/project` what an admin does with the project itself, its people and
//! its invitations. A ticket for the connection on which documents are open is given here too. The project's settings, its tracker and what only an integration calls are not behind
//! it.

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};

use crate::auth::Caller;
use crate::error::ApiError;
use crate::http::AppState;
use crate::incoming::let_go_by;
use crate::routes::files;
use crate::routes::{
    admin, claims, dependencies, invitations, item_work, items, labels, live, news, notes, project,
    review, run_asks, run_changes, run_reviewers, run_setups, run_words, texts,
};
use crate::ui::candidates;
use crate::ui::first_steps;
use crate::ui::kanban;
use crate::ui::project as project_page;
use crate::ui::run_control;
use crate::ui::run_feed;
use crate::ui::run_list;
use crate::ui::run_marks;
use crate::ui::session::{ScriptSession, UiSession};

mod claim;
mod mail;
mod message;
mod session;

use claim::claim;
use message::write_to;

/// The header a script sends the page's form token in.
pub const FORM_TOKEN_HEADER: &str = "x-form-token";

/// The header a script names the member of its page in.
pub const PAGE_MEMBER_HEADER: &str = "x-page-member";

/// The routes behind the door.
pub fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/ui/api/first-steps", get(first_steps::read))
        .route("/ui/api/kanban", get(kanban::board))
        .route("/ui/api/kanban/items/{id}", get(kanban::item))
        .route("/ui/api/kanban/items/{id}/impact", get(kanban::impact))
        .route("/ui/api/runs", get(run_list::list))
        .route("/ui/api/runs/{run}", patch(run_marks::change))
        .route("/ui/api/runs/{run}/seen", put(run_marks::seen))
        .route("/ui/api/runs/{run}/steps", get(run_feed::steps))
        .route("/ui/api/runs/{run}/changes", get(run_changes::read))
        .route("/ui/api/runs/{run}/asks", post(run_asks::ask))
        .route("/ui/api/runs/{run}/asks/{ask}", get(run_asks::read))
        .route("/ui/api/runs/{run}/reviewers", get(run_reviewers::read))
        .route(
            "/ui/api/runs/{run}/words",
            put(run_words::say).delete(run_words::take_back),
        )
        .route(
            "/ui/api/run-listeners/{checkout}/asks",
            post(run_setups::ask).layer(DefaultBodyLimit::max(run_setups::ASK_BODY_LIMIT)),
        )
        .route(
            "/ui/api/run-listeners/{checkout}/asks/{ask}",
            get(run_setups::read),
        )
        .route("/ui/api/candidates/published", get(candidates::published))
        .route("/ui/api/run-control", get(run_control::control))
        .route("/ui/api/run-orders", post(run_control::place))
        .route("/ui/api/run-orders/{id}", delete(run_control::withdraw))
        .route("/ui/api/items", post(items::create))
        .route("/ui/api/items/{id}", patch(item_work::edit))
        .route("/ui/api/items/{id}/move", post(item_work::move_item))
        .route(
            "/ui/api/items/{id}/dependencies",
            post(dependencies::add).delete(dependencies::remove),
        )
        .route(
            "/ui/api/items/{id}/links",
            post(item_work::link).delete(item_work::unlink),
        )
        .route("/ui/api/items/{id}/holds", post(item_work::hold))
        .route("/ui/api/items/{id}/holds/{hold}", delete(item_work::lift))
        .route("/ui/api/items/{id}/notes", post(notes::add))
        .route(
            "/ui/api/items/{id}/notes/{note}",
            patch(notes::change).delete(notes::remove),
        )
        .route(
            "/ui/api/items/{id}/notes/{note}/reactions/{reaction}",
            put(notes::react).delete(notes::take_reaction_back),
        )
        .route(
            "/ui/api/items/{id}/follow",
            put(news::follow).delete(news::unfollow),
        )
        .route("/ui/api/items/{id}/files/{file}", delete(files::remove))
        .route("/ui/api/items/{id}/stage", post(item_work::stage))
        .route("/ui/api/items/{id}/drop", post(item_work::drop))
        .route("/ui/api/items/{id}/claim", post(claim))
        .route("/ui/api/items/{id}/release", post(claims::release))
        .route("/ui/api/items/{id}/review", post(review::start))
        .route("/ui/api/items/{id}/review/drop", post(review::drop))
        .route("/ui/api/threads", post(write_to))
        .route(
            "/ui/api/labels",
            get(labels::list).put(labels::save).delete(labels::delete),
        )
        .route("/ui/api/live/ticket", post(live::ticket))
        .route("/ui/api/projects", post(project::make))
        .route(
            "/ui/api/project",
            get(project_page::read).patch(project::change),
        )
        .route("/ui/api/project/ending", get(project_page::ending))
        .route("/ui/api/project/end", post(project_page::end))
        .route("/ui/api/project/keep", post(project::keep))
        .route("/ui/api/project/members", post(admin::add_member))
        .route(
            "/ui/api/project/members/{handle}",
            patch(admin::change_role).delete(admin::remove_member),
        )
        .route(
            "/ui/api/project/members/{handle}/holdings",
            get(admin::holdings),
        )
        .route(
            "/ui/api/project/members/{handle}/tokens",
            post(admin::rotate_token),
        )
        .route(
            "/ui/api/project/invitations",
            get(invitations::list).post(invitations::make),
        )
        .route(
            "/ui/api/project/invitations/{id}",
            delete(invitations::withdraw),
        )
        .route(
            "/ui/api/me/mail",
            get(mail::read).put(mail::set).delete(mail::remove),
        )
        .route("/ui/api/me/mail/confirm", post(mail::confirm))
        .route("/ui/api/me/mail/signs-in", put(mail::allow))
        .route("/ui/api/texts", get(texts::list))
        .route(
            "/ui/api/texts/{name}",
            put(texts::save).delete(texts::forget),
        )
        .route_layer(middleware::from_fn_with_state(state, admit))
        .route("/ui/api/session", post(session::change))
}

/// Lets a request of a signed-in browser through as its member, with its session, and keeps the browser's
/// cookie as long as the session it moved forward.
pub async fn admit(
    session: Result<ScriptSession, ApiError>,
    mut request: Request,
    next: Next,
) -> Response {
    let session = match session.and_then(|ScriptSession(session)| may_ask(session, &request)) {
        Ok(session) => session,
        Err(refused) => {
            let_go_by(request.into_body()).await;
            return refused.into_response();
        }
    };
    let extensions = request.extensions_mut();
    extensions.insert(Caller(session.actor().clone()));
    extensions.insert(session.clone());
    let mut response = next.run(request).await;
    if let Some(cookie) = session.cookie() {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

/// The session, when the request carries its form token, or changes nothing and names no other member
/// than the session's.
fn may_ask(session: UiSession, request: &Request) -> Result<UiSession, ApiError> {
    if request.method().is_safe() {
        let member = session.actor().member.to_string();
        let is_theirs = request
            .headers()
            .get(PAGE_MEMBER_HEADER)
            .is_none_or(|named| named.as_bytes() == member.as_bytes());
        return is_theirs
            .then_some(session)
            .ok_or_else(ApiError::unauthorized);
    }
    carries_form_token(&session, request.headers())?;
    Ok(session)
}

/// Whether a request carries the form token of the session it was sent with.
fn carries_form_token(session: &UiSession, headers: &HeaderMap) -> Result<(), ApiError> {
    let token = headers
        .get(FORM_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok());
    if session.accepts(token) {
        return Ok(());
    }
    Err(ApiError::new(
        StatusCode::FORBIDDEN,
        "form_expired",
        tr!("this page was opened under another session; reload it and try again"),
    ))
}
