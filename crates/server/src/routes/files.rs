//! The files of a work item: a member attaches one, everybody who reads the item reads it, and whoever
//! attached it or an admin removes it.
//!
//! What a file holds travels as it is, not inside JSON: it is the body of the request that attaches
//! it and of the answer that reads it. Whether a file may be attached is decided before its body is
//! read, and again in the transaction that stores it.

use axum::body::Body;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::Actor;
use yw_app::use_cases::AttachFileInput;
use yw_domain::ids::{FileId, ItemId};
use yw_domain::item::{AttachedFile, FileName, SendingKey};
use yw_domain::run::order::ItemDigest;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{file_in_path, item_in_path, parse_required};
use crate::file_answer::{Served, serve};
use crate::http::AppState;
use crate::incoming::Incoming;
use crate::routes::item_work::path_item;
use crate::views::files::FileView;
use crate::views::reply;

/// The query of `POST /v1/items/{id}/files`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachQuery {
    name: Option<String>,
    key: Option<String>,
    #[serde(default)]
    draft: bool,
}

#[derive(Serialize)]
struct AttachedAnswer {
    file: FileView,
    existing: bool,
}

/// Attaches the file the body holds to the item: `201` with it, `200` when the same `key` stored it
/// before. With `draft=true` it waits for the note of the caller's that names it.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` naming `name`, `key` or `body`;
/// `file_too_large`, `too_many_files` and `files_full`; `too_many_uploads` when no turn came;
/// `not_found`; and the refusals of a caller, whose body goes by as every other refused one does.
pub async fn attach(
    State(state): State<AppState>,
    caller: Result<Authed, ApiError>,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<AttachQuery>, QueryRejection>,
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
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<AttachQuery>, QueryRejection>,
    content: &mut Incoming,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Query(query) = query?;
    let input = AttachFileInput {
        item,
        name: parse_required("name", query.name.as_deref(), FileName::parse)?,
        key: parse_required("key", query.key.as_deref(), SendingKey::parse)?,
        draft: query.draft,
    };
    let attach = &state.app.attach_file;
    if let Some(file) = attach.announce(actor, &input, content.declared()).await? {
        let file = FileView::of(file);
        let existing = true;
        return Ok(reply(StatusCode::OK, &AttachedAnswer { file, existing }));
    }
    let _place = (state.files.uploads.take(actor).await).ok_or_else(ApiError::too_many_uploads)?;
    let content = content.read(AttachedFile::MOST_BYTES).await?;
    let made = attach.execute(actor, input, content).await?;
    let status = if made.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let answer = AttachedAnswer {
        file: FileView::of(made.file),
        existing: made.existing,
    };
    Ok(reply(status, &answer))
}

#[derive(Serialize)]
struct FilesAnswer {
    files: Vec<FileView>,
    digest: ItemDigest,
}

/// Every file of the item and of the notes on it, in the order they were attached, with the digest
/// of what the item says to do at that moment.
///
/// # Errors
/// `not_found`.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let listed = (state.app.list_files.execute(&actor, path_item(path)?)).await?;
    let answer = FilesAnswer {
        files: FileView::of_all(listed.files),
        digest: listed.digest,
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// What a file holds, served as [`crate::file_answer`] says.
///
/// # Errors
/// `not_found`; `too_many_downloads` when no turn came.
pub async fn open(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
    asked: HeaderMap,
) -> Result<Response, ApiError> {
    serve_file(&state, &actor, file_of(path)?, &asked).await
}

/// The answer that carries a file to `actor`: `304` without what it holds when they have it.
///
/// # Errors
/// As [`open`].
pub async fn serve_file(
    state: &AppState,
    actor: &Actor,
    (item, id): (ItemId, FileId),
    asked: &HeaderMap,
) -> Result<Response, ApiError> {
    let open = &state.app.open_file;
    let file = open.find(actor, item, id).await?;
    let served = Served::file(actor.project, &file);
    let content = open.execute(actor, item, id);
    serve(&state.files, actor, &served, asked, content).await
}

/// The query of `DELETE /v1/items/{id}/files/{file}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveQuery {
    #[serde(default)]
    draft: bool,
}

#[derive(Serialize)]
struct RemovedAnswer {
    /// Whether there was one to remove.
    removed: bool,
}

/// Removes a file. With `draft=true` it goes only while it still waits for a note of the caller's:
/// one that a note took stays, and `removed` is `false`.
///
/// # Errors
/// `forbidden` for an integration, and for a file another member attached unless the caller is an
/// admin; `invalid_request` for an unknown query; `not_found`.
pub async fn remove(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<RemoveQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let (item, file) = file_of(path)?;
    let Query(query) = query?;
    let remove = &state.app.remove_file;
    let removed = if query.draft {
        remove.execute_draft(&actor, item, file).await?
    } else {
        remove.execute(&actor, item, file).await?
    };
    Ok(reply(StatusCode::OK, &RemovedAnswer { removed }))
}

/// The item and its file that a path names.
///
/// # Errors
/// The not-found refusal for a segment that is not an id.
pub fn file_of(
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<(ItemId, FileId), ApiError> {
    let Path((item, file)) = path?;
    Ok((item_in_path(&item)?, file_in_path(&file)?))
}
