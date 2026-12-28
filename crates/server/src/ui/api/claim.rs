//! A claim made in the browser.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::response::Response;
use serde::Deserialize;

use yw_app::use_cases::ClaimItemInput;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::item_in_path;
use crate::http::AppState;
use crate::routes::claims;
use crate::ui::web_session::browser_session;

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
pub(super) async fn claim(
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
