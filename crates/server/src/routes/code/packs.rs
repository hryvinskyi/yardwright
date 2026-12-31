//! The packs that a snapshot consists of: taken from its publisher, and given to whoever puts it into a
//! graph of their own. A pack travels as one gzip member of its text.

use std::io::{self, Write};

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flate2::Compression;
use flate2::write::GzEncoder;
use serde::Deserialize;
use tokio::task::spawn_blocking;

use yw_app::Actor;
use yw_code_model::digest::Digest;
use yw_code_model::publication::{
    ArchiveError, MOST_PACK_BYTES, MOST_SENT_BYTES, Manifest, Pack, PackKind, Receipt,
};
use yw_code_team::CodeError;

use super::{named, repository};
use crate::auth::Authed;
use crate::error::ApiError;
use crate::file_answer::file_body;
use crate::gzip::{self, unpack};
use crate::http::AppState;
use crate::incoming::Incoming;

/// Takes a pack of a publication. The same one twice is one.
///
/// # Errors
/// `pack_too_large` for a body that is too long, or holds too much; `invalid_pack` for one that is not a
/// gzip member of the pack its digest names, and for a pack the publication has no use for; `pack_taken`;
/// `publication_too_large`; `publication_state`; `texts_off`; `not_found` for a publication that is not
/// the caller's; `code_graph_busy` when no turn came; and the refusals of a caller, whose body goes by.
pub async fn take(
    State(state): State<AppState>,
    caller: Result<Authed, ApiError>,
    path: Result<Path<(String, String, String)>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Receipt>, ApiError> {
    let mut content = Incoming::of(&headers, body);
    let taken = match caller {
        Ok(Authed(actor)) => take_in(&state, &actor, path, &mut content).await,
        Err(refused) => Err(refused),
    };
    content.discard().await;
    taken.map(Json)
}

async fn take_in(
    state: &AppState,
    actor: &Actor,
    path: Result<Path<(String, String, String)>, PathRejection>,
    content: &mut Incoming,
) -> Result<Receipt, ApiError> {
    let graphs = state.code.graphs()?;
    let Path((repo, publication, digest)) = path?;
    let repo = repository(&repo)?;
    let publication = named("publication", &publication)?;
    let digest = named("pack", &digest)?;
    let turn = graphs.packs.uploads.take(actor).await;
    let _place = turn.ok_or(CodeError::Full)?;
    let sent = content.read_or(bytes(MOST_SENT_BYTES), ApiError::pack_too_large);
    let sent = sent.await?;
    let pack = apart(move || opened(&digest, &sent)).await??;
    let received = graphs.send.execute(actor, &repo, publication, pack);
    Ok(received.await?)
}

/// The pack that a body holds.
fn opened(digest: &Digest, sent: &[u8]) -> Result<Pack, ApiError> {
    let invalid = |reason| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_pack", reason);
    let text = unpack(sent, MOST_PACK_BYTES).map_err(|refused| match refused {
        gzip::Refused::TooLarge => ApiError::pack_too_large(bytes(MOST_PACK_BYTES)),
        gzip::Refused::NoMember => {
            invalid("a pack is sent as one gzip member with nothing behind it")
        }
    })?;
    let text = String::from_utf8(text).map_err(|_| invalid("a pack is a text in UTF-8"))?;
    let pack = Pack::open(digest, &text).map_err(ArchiveError::Pack);
    pack.map_err(|error| CodeError::Archive(error).into())
}

/// What the snapshot consists of.
///
/// # Errors
/// `not_found` for a repository that is not there or is closed to the caller; `view_expired` for a
/// snapshot that no branch has any more.
pub async fn manifest(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Json<Manifest>, ApiError> {
    let graphs = state.code.graphs()?;
    let Path((repo, snapshot)) = path?;
    let repo = repository(&repo)?;
    let snapshot = named("snapshot", &snapshot)?;
    let manifest = graphs.restore.manifest(&actor, &repo, snapshot);
    Ok(Json(manifest.await?))
}

/// The query of `GET /v1/code/{repo}/snapshots/{digest}/packs/{kind}`.
#[derive(Deserialize)]
pub struct PackQuery {
    /// The place where the pack before ended.
    after: Option<String>,
}

/// The next pack of a kind; `204` when there are no more.
///
/// # Errors
/// As [`manifest`]; `texts_off` for texts while the settings keep none; `invalid_pack` for a place that
/// is none; `code_graph_busy` when no turn came.
pub async fn give(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String, PackKind)>, PathRejection>,
    query: Result<Query<PackQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let graphs = state.code.graphs()?;
    let Path((repo, snapshot, kind)) = path?;
    let repo = repository(&repo)?;
    let snapshot = named("snapshot", &snapshot)?;
    let Query(PackQuery { after }) = query?;
    let turn = graphs.packs.downloads.take(&actor).await;
    let place = turn.ok_or(CodeError::Full)?;
    let next = graphs.restore.pack(&actor, &repo, snapshot, kind, after);
    let Some(pack) = next.await? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let packed = apart(move || packed(&pack)).await?.map_err(|error| {
        tracing::error!(error = %error, "a pack could not be written");
        ApiError::internal()
    })?;
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/gzip"),
        ),
        (header::CONTENT_LENGTH, HeaderValue::from(packed.len())),
    ];
    let body = file_body(packed, place, graphs.packs.timeout);
    Ok((headers, body).into_response())
}

fn packed(pack: &Pack) -> io::Result<Vec<u8>> {
    let text = pack.encode().map_err(io::Error::other)?;
    let mut member = GzEncoder::new(Vec::new(), Compression::fast());
    member.write_all(text.as_bytes())?;
    member.finish()
}

/// Does what takes long apart from the threads that answer requests.
async fn apart<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    spawn_blocking(work).await.map_err(|error| {
        tracing::error!(error = %error, "work on a pack ended abnormally");
        ApiError::internal()
    })
}

fn bytes(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}
