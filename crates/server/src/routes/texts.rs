//! `GET /v1/texts`, and `PUT` and `DELETE /v1/texts/{name}`: the texts a member keeps for themself to
//! put into what they write.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_domain::saved_text::{SavedText, SavedWords, TextName};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_required};
use crate::http::AppState;
use crate::views::{Done, reply};

#[derive(Serialize)]
struct TextsAnswer {
    texts: Vec<TextView>,
}

#[derive(Serialize)]
struct TextView {
    /// What the caller calls it by.
    name: String,
    /// What it puts into what they write.
    words: String,
}

impl TextView {
    fn of(text: &SavedText) -> Self {
        Self {
            name: text.name.to_string(),
            words: text.words.to_string(),
        }
    }
}

/// Lists the caller's texts, by name.
///
/// # Errors
/// `forbidden` for an integration.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let kept = state.app.saved_texts.list(&actor).await?;
    let texts = kept.iter().map(TextView::of).collect();
    Ok(reply(StatusCode::OK, &TextsAnswer { texts }))
}

/// The body of `PUT /v1/texts/{name}`.
#[derive(Deserialize)]
pub struct TextBody {
    words: Option<String>,
    /// The name of the text this one takes the place of; a new text has none.
    instead_of: Option<String>,
}

/// Keeps a text for the caller under the name of the address.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a field that breaks its rule; `not_found`
/// when the text to replace is not there; the answer for the use case's refusal.
pub async fn save(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<TextBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let name = path_name(path)?;
    let Json(body) = body?;
    let said = SavedText {
        name,
        words: parse_required("words", body.words.as_deref(), SavedWords::parse)?,
    };
    let instead_of = body
        .instead_of
        .as_deref()
        .map(|text| parse("instead_of", text, TextName::parse))
        .transpose()?;
    let texts = &state.app.saved_texts;
    texts.save(&actor, &said, instead_of.as_ref()).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

/// Deletes the caller's text of that name, if there is one.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a text that is no name.
pub async fn forget(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let name = path_name(path)?;
    state.app.saved_texts.forget(&actor, &name).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

fn path_name(path: Result<Path<String>, PathRejection>) -> Result<TextName, ApiError> {
    let Path(name) = path?;
    parse("name", &name, TextName::parse)
}
