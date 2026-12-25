//! The files of a work item: a member attaches one, everybody who reads the item reads it, and whoever
//! attached it or an admin removes it.
//!
//! What a file holds travels as it is, not inside JSON: it is the body of the request that attaches
//! it and of the answer that reads it. Whether a file may be attached is decided before its body is
//! read, and again in the transaction that stores it.

use std::time::Duration;

use axum::body::{Body, BodyDataStream, Bytes};
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

use tokio::time::timeout;
use yw_app::use_cases::AttachFileInput;
use yw_app::{Actor, AppError};
use yw_domain::ids::{FileId, ItemId};
use yw_domain::item::{AttachedFile, FileName, FileRefused, SendingKey};
use yw_domain::run::order::ItemDigest;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{file_in_path, item_in_path, parse_required};
use crate::file_answer::{file_body, file_headers, has_it};
use crate::http::AppState;
use crate::routes::item_work::path_item;
use crate::views::files::FileView;
use crate::views::reply;

/// How long the body of a refused request may take to go by.
const GOING_BY: Duration = Duration::from_secs(120);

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
    if let Some(file) = attach.announce(actor, &input, content.declared).await? {
        let file = FileView::of(file);
        let existing = true;
        return Ok(reply(StatusCode::OK, &AttachedAnswer { file, existing }));
    }
    let _place = (state.files.uploads.take(actor).await).ok_or_else(ApiError::too_many_uploads)?;
    let made = attach.execute(actor, input, content.read().await?).await?;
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

/// Lets the body of a refused request go by, for two minutes at most. A connection closed on what is
/// still being sent would reach the sender in place of the answer.
pub async fn let_go_by(body: Body) {
    let mut content = Incoming::of(&HeaderMap::new(), body);
    if timeout(GOING_BY, content.discard()).await.is_err() {
        tracing::debug!("the body of a refused request took too long to go by");
    }
}

/// The body of a request that attaches a file.
struct Incoming {
    /// How many bytes its sender says are coming.
    declared: Option<u64>,
    /// What is still coming; `None` once it ended or broke off.
    rest: Option<BodyDataStream>,
    /// How many bytes came.
    came: u64,
}

impl Incoming {
    fn of(headers: &HeaderMap, body: Body) -> Self {
        let declared = headers.get(header::CONTENT_LENGTH);
        Self {
            declared: declared.and_then(|value| value.to_str().ok()?.parse().ok()),
            rest: Some(body.into_data_stream()),
            came: 0,
        }
    }

    async fn next(&mut self) -> Option<Result<Bytes, axum::Error>> {
        let chunk = self.rest.as_mut()?.next().await;
        match &chunk {
            Some(Ok(chunk)) => self.came += u64::try_from(chunk.len()).unwrap_or(u64::MAX),
            Some(Err(_)) | None => self.rest = None,
        }
        chunk
    }

    /// Reads it whole, and no more than one file holds.
    async fn read(&mut self) -> Result<Vec<u8>, ApiError> {
        let expected = self.declared.unwrap_or(0).min(AttachedFile::MOST_BYTES);
        let mut content = Vec::with_capacity(usize::try_from(expected).unwrap_or(0));
        while let Some(chunk) = self.next().await {
            let chunk = chunk.map_err(|error| {
                tracing::debug!(error = %error, "a file broke off on its way in");
                ApiError::invalid_field("body", &"it broke off before the whole file came")
            })?;
            if self.came > AttachedFile::MOST_BYTES {
                return Err(AppError::from(FileRefused::TooLarge).into());
            }
            content.extend_from_slice(&chunk);
        }
        Ok(content)
    }

    /// Lets what is still coming go by, as [`let_go_by`] does, up to the size of one file.
    async fn discard(&mut self) {
        while self.came <= AttachedFile::MOST_BYTES && self.next().await.is_some() {}
    }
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

/// What a file holds, served as [`file_headers`] says.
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
    let mut headers = file_headers(actor.project, &file);
    if has_it(asked, actor.project, &file) {
        return Ok((StatusCode::NOT_MODIFIED, headers).into_response());
    }
    let turn = state.files.downloads.take(actor).await;
    let place = turn.ok_or_else(ApiError::too_many_downloads)?;
    let content = open.execute(actor, item, id).await?;
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(content.len()));
    let body = file_body(content, place, state.files.timeout);
    Ok((StatusCode::OK, headers, body).into_response())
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
