//! The pictures the story of a run names: `PUT /v1/runs/{run}/pictures/{sha256}` takes one from the
//! machine the run works on, and a page shows it to whoever reads the story.
//!
//! What a picture holds travels as it is, as that of a file does. Whether it is taken is decided
//! before its body is read, and again in the transaction that stores it.

use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};

use yw_app::Actor;
use yw_app::use_cases::PictureAnnounced;
use yw_domain::run::RunKey;
use yw_domain::run::view::{Picture, PictureDigest};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{picture_in_path, run_in_path};
use crate::file_answer::{Served, serve};
use crate::http::AppState;
use crate::incoming::Incoming;

/// Takes the picture the body holds: `204`, also for one the server has no use for any more.
///
/// # Errors
/// `forbidden` for an integration; `not_found` for a run nobody reported and for another member's;
/// `picture_not_named` when the story does not name it; `files_full`; `too_many_uploads` when no
/// turn came; `file_too_large`, `not_a_picture` and `picture_mismatch` for what the body holds; and
/// the refusals of a caller, whose body goes by as every other refused one does.
pub async fn send(
    State(state): State<AppState>,
    caller: Result<Authed, ApiError>,
    path: Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, ApiError> {
    let mut content = Incoming::of(&headers, body);
    let answer = match caller {
        Ok(Authed(actor)) => take_in(&state, &actor, path, &mut content).await,
        Err(refused) => Err(refused),
    };
    content.discard().await;
    answer
}

async fn take_in(
    state: &AppState,
    actor: &Actor,
    path: Result<Path<(String, String)>, PathRejection>,
    content: &mut Incoming,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let (run, sha256) = picture_of(path)?;
    let pictures = &state.app.run_pictures;
    match pictures.announce(actor, run.clone(), &sha256).await? {
        PictureAnnounced::Settled => {}
        PictureAnnounced::Awaited => {
            let turn = state.files.uploads.take(actor).await;
            let _place = turn.ok_or_else(ApiError::too_many_uploads)?;
            let content = content.read(Picture::MAX_BYTES).await?;
            pictures.keep(actor, run, &sha256, content).await?;
        }
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The answer that carries a picture of a run's story to `actor`, served as a file of an item is.
///
/// # Errors
/// `not_found`, in the same words, for a picture there is not and for one `actor` is not told of;
/// `too_many_downloads` when no turn came.
pub async fn serve_picture(
    state: &AppState,
    actor: &Actor,
    (run, sha256): (RunKey, PictureDigest),
    asked: &HeaderMap,
) -> Result<Response, ApiError> {
    let pictures = &state.app.run_pictures;
    pictures.find(actor, &run, &sha256).await?;
    let served = Served::picture(actor.project, &sha256);
    let content = pictures.read(actor, &run, &sha256);
    serve(&state.files, actor, &served, asked, content).await
}

/// The run and the picture of its story that a path names.
///
/// # Errors
/// The refusal naming `run` for a text that is no key of a run; the not-found refusal for one that
/// names no picture.
pub fn picture_of(
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<(RunKey, PictureDigest), ApiError> {
    let Path((run, sha256)) = path?;
    Ok((run_in_path(&run)?, picture_in_path(&sha256)?))
}
