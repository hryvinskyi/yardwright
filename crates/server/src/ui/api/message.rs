//! A message to a member about an item, written in the browser.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::Response;
use serde::Deserialize;

use yw_app::use_cases::{Addressees, StartThreadInput};
use yw_domain::handle::Handle;
use yw_domain::message::{Body, Importance, Subject};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{item_in_body, parse_required};
use crate::http::AppState;
use crate::routes::threads;
use crate::ui::web_session::web_label;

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
pub(super) async fn write_to(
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
