//! `PUT /v1/runs/{run}/changes`: what a member's run changed, told by its machine, and
//! `GET /ui/api/runs/{run}/changes`, where that member reads it in the browser.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use yw_domain::run::changes::RunChanges;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{required, run_in_path};
use crate::http::AppState;
use crate::views::{Done, reply};

/// The body of `PUT /v1/runs/{run}/changes`.
#[derive(Deserialize)]
pub struct ChangesBody {
    changes: Option<Value>,
}

impl ChangesBody {
    fn changes(self) -> Result<RunChanges, ApiError> {
        serde_json::from_value(required("changes", self.changes)?)
            .map_err(|error| ApiError::invalid_field("changes", &error))
    }
}

/// The answer of `GET /ui/api/runs/{run}/changes`.
#[derive(Serialize)]
struct ChangesAnswer {
    /// `None` when nothing is kept of what the run changed.
    changes: Option<RunChanges>,
}

/// Keeps what a member's run changed, in place of what was told before.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a key yw does not make and for changes that
/// break a rule; `not_found` for a run nobody reported and for another member's.
pub async fn tell(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<ChangesBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Json(body) = body?;
    state
        .app
        .run_changes
        .tell(&actor, run, &body.changes()?)
        .await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

/// What the viewer's run changed.
///
/// # Errors
/// `invalid_request` for a key yw does not make; `not_found` for a run nobody reported and for
/// another member's.
pub async fn read(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let changes = state.app.run_changes.read(&actor, run).await?;
    Ok(reply(StatusCode::OK, &ChangesAnswer { changes }))
}
