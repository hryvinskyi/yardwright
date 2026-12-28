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
//! What a member asks of their own machine (`/ui/api/run-orders`, `/ui/api/runs/{run}/asks`) is the
//! exception: no route under `/v1` asks it. An order has a program run on the member's machine under
//! their name, an ask has it send what its programs printed or open a tree there, and a bearer token
//! lies in files and environments that agents read; so only somebody signed in to the browser asks,
//! and what that machine says comes back under `/v1`.
//!
//! The door opens only what a person does with a work item and its runs, with the project's labels,
//! with the news of the items they follow and with the texts they save for themself. The routes of an admin, of the tokens and of
//! the integrations are not behind it.

use std::collections::BTreeMap;

use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde::Deserialize;

use yw_app::use_cases::{Addressees, ClaimItemInput, StartThreadInput};
use yw_domain::handle::Handle;
use yw_domain::message::{Body, Importance, Subject};

use crate::auth::{Authed, Caller};
use crate::error::ApiError;
use crate::fields::{item_in_body, item_in_path, parse_required};
use crate::http::AppState;
use crate::incoming::let_go_by;
use crate::routes::files;
use crate::routes::{
    claims, dependencies, item_work, items, labels, news, notes, review, run_asks, run_changes,
    run_reviewers, run_words, texts, threads,
};
use crate::ui::kanban;
use crate::ui::run_control;
use crate::ui::run_feed;
use crate::ui::session::{ScriptSession, UiSession};
use crate::ui::web_session::{browser_session, web_label};

/// The header a script sends the page's form token in.
pub const FORM_TOKEN_HEADER: &str = "x-form-token";

/// The header a script names the member of its page in.
pub const PAGE_MEMBER_HEADER: &str = "x-page-member";

/// The routes behind the door.
pub fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/ui/api/kanban", get(kanban::board))
        .route("/ui/api/kanban/items/{id}", get(kanban::item))
        .route("/ui/api/runs/{run}/steps", get(run_feed::steps))
        .route("/ui/api/runs/{run}/changes", get(run_changes::read))
        .route("/ui/api/runs/{run}/asks", post(run_asks::ask))
        .route("/ui/api/runs/{run}/asks/{ask}", get(run_asks::read))
        .route("/ui/api/runs/{run}/reviewers", get(run_reviewers::read))
        .route(
            "/ui/api/runs/{run}/words",
            put(run_words::say).delete(run_words::take_back),
        )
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
        .route("/ui/api/texts", get(texts::list))
        .route(
            "/ui/api/texts/{name}",
            put(texts::save).delete(texts::forget),
        )
        .route_layer(middleware::from_fn_with_state(state, admit))
}

/// Lets a request of a signed-in browser through as its member, and keeps the browser's cookie as
/// long as the session it moved forward.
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
    request
        .extensions_mut()
        .insert(Caller(session.actor().clone()));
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
    let token = request
        .headers()
        .get(FORM_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok());
    if session.accepts(token) {
        return Ok(session);
    }
    Err(ApiError::new(
        StatusCode::FORBIDDEN,
        "form_expired",
        "this page was opened under another session; reload it and try again",
    ))
}

/// The body of a claim made in the browser.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimBody {
    /// The areas to hold, `repo:area`.
    areas: Vec<String>,
}

/// `POST /ui/api/items/{id}/claim`: claims the item from the person's browser session, holding the
/// areas named, and answers what `POST /v1/items/{id}/claim` answers.
///
/// # Errors
/// As the claim under `/v1`.
async fn claim(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<ClaimBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(id) = path?;
    let item = item_in_path(&id)?;
    let Json(body) = body?;
    let input = ClaimItemInput {
        item,
        session: browser_session(&state, &actor).await?,
        areas: body.areas,
        wide: None,
        kind: None,
        branches: BTreeMap::new(),
    };
    claims::claim_item(&state, &actor, input, None).await
}

/// The body of a message to a member about an item, written in the browser.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageBody {
    /// The item it is about.
    item: Option<u64>,
    /// The handle of the member it goes to.
    to: Option<String>,
    /// Its subject.
    subject: Option<String>,
    /// What it says.
    body: Option<String>,
    /// The key of its sending, by which the same message sent again is known.
    key: Option<String>,
}

/// `POST /ui/api/threads`: starts a conversation with one member about an item, signed as written
/// in the browser, and answers what `POST /v1/threads` answers.
///
/// # Errors
/// As `POST /v1/threads`; `invalid_request` for a missing `item` or `to` as well.
async fn write_to(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<MessageBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let input = StartThreadInput {
        subject: parse_required("subject", body.subject.as_deref(), Subject::parse)?,
        to: Addressees::Members(vec![parse_required(
            "to",
            body.to.as_deref(),
            Handle::parse,
        )?]),
        item: Some(item_in_body("item", body.item)?),
        label: web_label()?,
        body: parse_required("body", body.body.as_deref(), Body::parse)?,
        importance: Importance::Normal,
        ack_required: false,
    };
    threads::start_with(&state, &actor, input, body.key.as_deref()).await
}
