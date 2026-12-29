//! The pictures a member adds to what they say to the agent of a run of theirs: `GET`, `PUT` and
//! `DELETE /v1/runs/{run}/words/pictures/{key}`. A picture is sent ahead, and the words that go with it
//! name it by its key.
//!
//! What a picture holds travels as it is, as that of a file does. Whether it is taken is decided
//! before its body is read, and again in the transaction that stores it.

use axum::body::Body;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::Actor;
use yw_app::use_cases::NewWordPicture;
use yw_domain::item::{AttachedFile, FileName, SendingKey};
use yw_domain::run::RunKey;
use yw_domain::run::words::WordPicture;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_required, run_in_path};
use crate::file_answer::{Served, serve};
use crate::http::AppState;
use crate::incoming::Incoming;
use crate::views::reply;

/// The query of `PUT /v1/runs/{run}/words/pictures/{key}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendQuery {
    name: Option<String>,
}

#[derive(Serialize)]
struct SentAnswer {
    picture: WordPicture,
}

/// Takes the picture the body holds: `201` with it, `200` when it was sent under this key before.
///
/// # Errors
/// `forbidden` for an integration; `not_found` for a run nobody reported and for another member's;
/// `invalid_request` naming `run`, `key`, `name` or `body`; `invalid_query` for another parameter;
/// `run_over`; `too_many_pictures`; `file_too_large` and `files_full`; `too_many_uploads` when no turn
/// came; `not_a_picture` for what the body holds; and the refusals of a caller, whose body goes by as
/// every other refused one does.
pub async fn send(
    State(state): State<AppState>,
    caller: Result<Authed, ApiError>,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<SendQuery>, QueryRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, ApiError> {
    let mut content = Incoming::of(&headers, body);
    let answer = match caller {
        Ok(Authed(actor)) => take_in(&state, &actor, path, query, &mut content).await,
        Err(refused) => Err(refused),
    };
    content.discard().await;
    answer
}

async fn take_in(
    state: &AppState,
    actor: &Actor,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<SendQuery>, QueryRejection>,
    content: &mut Incoming,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let (run, key) = word_picture_of(path)?;
    let Query(query) = query?;
    let name = parse_required("name", query.name.as_deref(), FileName::parse)?;
    let sent = NewWordPicture { run, key, name };
    let pictures = &state.app.word_pictures;
    if let Some(picture) = pictures.announce(actor, &sent, content.declared()).await? {
        return Ok(reply(StatusCode::OK, &SentAnswer { picture }));
    }
    let _place = (state.files.uploads.take(actor).await).ok_or_else(ApiError::too_many_uploads)?;
    let content = content.read(AttachedFile::MOST_BYTES).await?;
    let made = pictures.keep(actor, sent, content).await?;
    let status = if made.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let picture = made.picture;
    Ok(reply(status, &SentAnswer { picture }))
}

/// What a picture holds, served as [`crate::file_answer`] says.
///
/// # Errors
/// As [`serve_word_picture`]; `invalid_request` naming `run` or `key`.
pub async fn open(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
    asked: HeaderMap,
) -> Result<Response, ApiError> {
    serve_word_picture(&state, &actor, word_picture_of(path)?, &asked).await
}

/// The answer that carries a picture for the agent of a run to `actor`: `304` without what it holds
/// when they have it.
///
/// # Errors
/// `forbidden` for an integration; `not_found` for a picture there is not, and in the same words for a
/// run nobody reported and for another member's; `too_many_downloads` when no turn came.
pub async fn serve_word_picture(
    state: &AppState,
    actor: &Actor,
    (run, key): (RunKey, SendingKey),
    asked: &HeaderMap,
) -> Result<Response, ApiError> {
    let pictures = &state.app.word_pictures;
    let picture = pictures.find(actor, &run, &key).await?;
    let served = Served::word_picture(actor.project, &run, &picture);
    let content = pictures.read(actor, &run, &key);
    serve(&state.files, actor, &served, asked, content).await
}

#[derive(Serialize)]
struct RemovedAnswer {
    /// Whether there was one to remove.
    removed: bool,
}

/// Removes a picture that no words name yet. One that words name stays, and `removed` is `false`.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` naming `run` or `key`; `not_found` for a run
/// nobody reported and for another member's.
pub async fn remove(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, ApiError> {
    let (run, key) = word_picture_of(path)?;
    let removed = state.app.word_pictures.remove(&actor, &run, &key).await?;
    Ok(reply(StatusCode::OK, &RemovedAnswer { removed }))
}

/// The run and the picture for its agent that a path names.
///
/// # Errors
/// The refusal naming `run` or `key` for a text of another form.
pub fn word_picture_of(
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<(RunKey, SendingKey), ApiError> {
    let Path((run, key)) = path?;
    Ok((run_in_path(&run)?, parse("key", &key, SendingKey::parse)?))
}
