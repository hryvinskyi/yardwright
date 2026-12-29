//! `PATCH /ui/api/runs/{run}` and `PUT /ui/api/runs/{run}/seen`: what a member keeps of a run of theirs,
//! which each member reads and changes of their own runs alone. Every member reads the name of a run.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_domain::run::marks::{MarksChange, RunMarks, RunName, RunNote};
use yw_domain::run::turn::RunTurn;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, required, run_in_path};
use crate::http::AppState;
use crate::views::{Done, reply};

/// What the member who runs a run keeps of it, for them alone.
#[derive(Debug, Serialize)]
pub(super) struct MarksView {
    /// The number a page names once it showed the run as it stands (`PUT /ui/api/runs/{run}/seen`).
    turned: u64,
    /// Whether it began to wait for them, or was over, after they last looked.
    new: bool,
    /// Whether it stays at the top of their runs.
    pinned: bool,
    /// Whether they put it into the archive.
    archived: bool,
}

impl MarksView {
    /// The `marks` of a run that stands as `turn` says.
    pub(super) fn of(marks: &RunMarks, turn: RunTurn) -> Self {
        Self {
            turned: turn.seq,
            new: marks.is_new(turn),
            pinned: marks.pinned,
            archived: marks.is_archived(turn),
        }
    }
}

/// The body of `PATCH /ui/api/runs/{run}`. What it leaves out stays as it is; an empty name or note goes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarksBody {
    name: Option<String>,
    note: Option<String>,
    pinned: Option<bool>,
    archived: Option<bool>,
}

/// The body of `PUT /ui/api/runs/{run}/seen`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeenBody {
    /// The `turned` of the run the page showed.
    turned: Option<u64>,
}

/// Changes what the caller keeps of their run.
///
/// # Errors
/// `forbidden` for an integration; `invalid_json` for a field the route does not know;
/// `invalid_request` for one that breaks its rule; `not_found` for a run nobody reported and for another
/// member's; `run_not_over` when a run that goes on was to go into the archive.
pub async fn change(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<MarksBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Json(body) = body?;
    let change = MarksChange {
        name: kept_or_gone("name", body.name.as_deref(), RunName::parse)?,
        session_name: None,
        note: kept_or_gone("note", body.note.as_deref(), RunNote::parse)?,
        pinned: body.pinned,
        archived: body.archived,
    };
    state.app.run_marking.change(&actor, run, change).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

/// Notes that the caller saw their run as a page showed it.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` without a number; `not_found` for a run nobody
/// reported and for another member's.
pub async fn seen(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<SeenBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Json(body) = body?;
    let shown = required("turned", body.turned)?;
    state.app.run_marking.see(&actor, run, shown).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

/// What becomes of a text a request may change: nothing when it does not name it, none for an empty one.
fn kept_or_gone<T, E: std::fmt::Display>(
    field: &str,
    text: Option<&str>,
    rule: impl FnOnce(&str) -> Result<T, E>,
) -> Result<Option<Option<T>>, ApiError> {
    match text {
        None => Ok(None),
        Some(text) if text.trim().is_empty() => Ok(Some(None)),
        Some(text) => parse(field, text, rule).map(|kept| Some(Some(kept))),
    }
}
