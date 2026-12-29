//! `GET`, `PUT` and `DELETE /v1/runs/{run}/words`, `POST /v1/runs/{run}/words/take` and
//! `POST /v1/runs/{run}/words/heard`: what a member says to the agent of a run of theirs, and the
//! process at the run's work asking for it. The browser says it and takes it back by `PUT` and
//! `DELETE`.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::use_cases::Saying;
use yw_domain::item::SendingKey;
use yw_domain::run::words::{PictureKeys, RunWords, SaidToRun};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_required, run_in_path};
use crate::http::AppState;
use crate::views::{Done, reply};

/// The body of `PUT /v1/runs/{run}/words`.
#[derive(Deserialize)]
pub struct WordsBody {
    /// The name the client gives this sending.
    key: Option<String>,
    text: Option<String>,
    /// The key of the words these replace.
    instead_of: Option<String>,
    /// The keys of the pictures that go with them; without it those of the words they replace do.
    pictures: Option<Vec<String>>,
}

impl WordsBody {
    fn saying(&self) -> Result<Saying, ApiError> {
        Ok(Saying {
            key: parse_required("key", self.key.as_deref(), SendingKey::parse)?,
            text: parse_required("text", self.text.as_deref(), RunWords::parse)?,
            instead_of: self
                .instead_of
                .as_deref()
                .map(|text| parse("instead_of", text, SendingKey::parse))
                .transpose()?,
            pictures: self.pictures.as_deref().map(picture_keys).transpose()?,
        })
    }
}

/// The pictures a body names.
fn picture_keys(named: &[String]) -> Result<PictureKeys, ApiError> {
    let keys = named
        .iter()
        .map(|text| parse("pictures", text, SendingKey::parse));
    PictureKeys::new(keys.collect::<Result<_, _>>()?)
        .map_err(|reason| ApiError::invalid_field("pictures", &reason))
}

/// Which words are meant.
#[derive(Deserialize)]
pub struct WordsNamed {
    key: Option<String>,
}

impl WordsNamed {
    fn key(&self) -> Result<SendingKey, ApiError> {
        parse_required("key", self.key.as_deref(), SendingKey::parse)
    }
}

/// How a `yw` asks for what waits.
#[derive(Deserialize)]
pub struct Asking {
    /// Whether it takes the pictures of words. One that does not know of them does not say so, and
    /// its version tells nothing: a build of its own may bear an old one.
    #[serde(default)]
    pictures: bool,
}

/// The answer of `GET /v1/runs/{run}/words` and of `POST /v1/runs/{run}/words/take`.
#[derive(Serialize)]
struct Waiting {
    /// What was said; `None` when nothing waits.
    words: Option<SaidToRun>,
}

/// Keeps what a member says to a run of theirs until the run has it.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a field that breaks its rule; `not_found`
/// for a run nobody reported and for another member's; `picture_gone` for pictures that cannot go with
/// these words; the answer for the use case's refusal.
pub async fn say(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<WordsBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Json(body) = body?;
    state.app.run_words.say(&actor, run, body.saying()?).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

/// Takes back what a member said and the run has not heard.
///
/// # Errors
/// Those of [`say`]; `run_words_heard` when the run has it already.
pub async fn take_back(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<WordsNamed>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Query(named) = query?;
    state
        .app
        .run_words
        .take_back(&actor, run, &named.key()?)
        .await?;
    Ok(reply(StatusCode::OK, &Done {}))
}

/// What waits to be heard by a run of the caller's. With `pictures=true` words that go with pictures
/// too; to a `yw` that does not say so, they do not wait.
///
/// # Errors
/// Those of [`take`].
pub async fn waiting(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<Asking>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Query(asking) = query?;
    let words = (state.app.run_words)
        .waiting(&actor, run, asking.pictures)
        .await?;
    Ok(reply(StatusCode::OK, &Waiting { words }))
}

/// Gives what waits to the process at the run's work, the same again until it says it has it; words
/// with pictures only with `pictures=true`, as in [`waiting`].
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a key yw does not make; `invalid_query`;
/// `not_found` for a run nobody reported and for another member's.
pub async fn take(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<Asking>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Query(asking) = query?;
    let words = (state.app.run_words)
        .hand_over(&actor, run, asking.pictures)
        .await?;
    Ok(reply(StatusCode::OK, &Waiting { words }))
}

/// Notes that the run has written down what was said to it.
///
/// # Errors
/// Those of [`take`].
pub async fn heard(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<WordsNamed>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Json(named) = body?;
    state
        .app
        .run_words
        .heard(&actor, run, &named.key()?)
        .await?;
    Ok(reply(StatusCode::OK, &Done {}))
}
