//! `POST /v1/run-orders/{id}/take` and `POST /v1/run-orders/{id}/end`: a machine says that it carries
//! out an order of its member's, and how that ended. No route here places an order or reads one of
//! another member's: a member places theirs in the browser ([`crate::ui`]).

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_domain::run::RunReason;
use yw_domain::session::CheckoutToken;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{made_run, parse, parse_required, run_order_in_path};
use crate::http::AppState;
use crate::views::{Done, reply};

/// The body of `POST /v1/run-orders/{id}/take`.
#[derive(Deserialize)]
pub struct TakeBody {
    /// The checkout that carries the order out.
    listener: Option<String>,
    /// The run it begins, for an order to start one.
    run: Option<String>,
}

/// The body of `POST /v1/run-orders/{id}/end`.
#[derive(Deserialize)]
pub struct EndBody {
    /// The checkout that carried the order out.
    listener: Option<String>,
    /// Why it was not carried out; none when it was.
    refused: Option<String>,
}

/// Has a checkout of the caller's take an order. Taking it again the same way changes nothing.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a field that breaks its rule; `not_found`
/// for an unknown order and for another member's; `run_order_gone` when it is not this checkout's
/// to take any more; why the run cannot begin; the answer for the use case's failure.
pub async fn take(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<TakeBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let id = run_order_in_path(&segment)?;
    let Json(body) = body?;
    let listener = parse_required("listener", body.listener.as_deref(), CheckoutToken::parse)?;
    let run = body
        .run
        .as_deref()
        .map(|run| parse("run", run, made_run))
        .transpose()?;
    let listeners = &state.app.run_listeners;
    listeners.take(&actor, id, &listener, run).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

/// Hears from a checkout of the caller's how an order ended.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a field that breaks its rule; `not_found`
/// for an unknown order and for another member's; `run_order_gone` for one of another checkout; the
/// answer for the use case's failure.
pub async fn end(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<EndBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let id = run_order_in_path(&segment)?;
    let Json(body) = body?;
    let listener = parse_required("listener", body.listener.as_deref(), CheckoutToken::parse)?;
    let refused = body
        .refused
        .as_deref()
        .map(|why| parse("refused", why, RunReason::parse))
        .transpose()?;
    let listeners = &state.app.run_listeners;
    listeners.end(&actor, id, &listener, refused).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}
