//! `GET`, `PUT` and `DELETE /v1/labels`: the labels the project's members mark its items with. A
//! label's name may hold `/`, so it travels in the body or the query string, never in the path.

use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_domain::colour::Colour;
use yw_domain::label::LabelName;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_required};
use crate::http::AppState;
use crate::views::labels::LabelView;
use crate::views::{Done, reply};

#[derive(Serialize)]
struct LabelsAnswer {
    labels: Vec<LabelView>,
}

/// Lists the project's labels, by name.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let kept = state.app.labels.list(&actor).await?;
    let labels = kept.into_iter().map(LabelView::of).collect();
    Ok(reply(StatusCode::OK, &LabelsAnswer { labels }))
}

/// The body of `PUT /v1/labels`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelBody {
    name: Option<String>,
    /// Gray for a new label nobody chose a colour for; the one it has for any other.
    colour: Option<String>,
    /// The name of the label this one takes the place of; a new label has none.
    instead_of: Option<String>,
}

/// Keeps a label of the project: a new one, or, with `instead_of`, the one of that name under the name
/// and in the colour given, on every item that has it.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a field that breaks its rule; `not_found`
/// when the label to replace is not there; the answer for the use case's refusal.
pub async fn save(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<LabelBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let name = parse_required("name", body.name.as_deref(), LabelName::parse)?;
    let colour = body
        .colour
        .as_deref()
        .map(|text| parse("colour", text, Colour::parse))
        .transpose()?;
    let instead_of = body
        .instead_of
        .as_deref()
        .map(|text| parse("instead_of", text, LabelName::parse))
        .transpose()?;
    let labels = &state.app.labels;
    labels
        .save(&actor, &name, colour, instead_of.as_ref())
        .await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

/// The query of `DELETE /v1/labels`.
#[derive(Deserialize)]
pub struct DeleteQuery {
    name: Option<String>,
}

#[derive(Serialize)]
struct DeletedAnswer {
    /// How many items had it.
    items: u64,
}

/// Deletes the label of that name, if there is one, and takes it off every item.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a text that is no name.
pub async fn delete(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<DeleteQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let name = parse_required("name", query.name.as_deref(), LabelName::parse)?;
    let items = state.app.labels.delete(&actor, &name).await?;
    Ok(reply(StatusCode::OK, &DeletedAnswer { items }))
}
