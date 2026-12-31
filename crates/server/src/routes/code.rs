//! The graphs of code that a team shares: `GET /v1/code` tells what is published, and
//! `POST /v1/code/{repo}/targets/back` turns a branch to an older snapshot of it. How a snapshot is
//! published stands in [`publications`], how what it consists of comes and goes in [`packs`], and what can
//! be asked of it in [`questions`].

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;

use yw_code_model::digest::Digest;
use yw_code_model::publication::{Pointer, Target};
use yw_code_team::{Catalogue, CodeError};
use yw_domain::repo::RepoId;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;

pub mod packs;
pub mod publications;
pub mod questions;

/// The repository that a path names. A text that is no name of one is answered as a repository that is
/// not there.
fn repository(text: &str) -> Result<RepoId, ApiError> {
    RepoId::parse(text).map_err(|_| CodeError::NoRepository.into())
}

/// The publication, the snapshot or the pack that a path names by its digest.
fn named(what: &str, text: &str) -> Result<Digest, ApiError> {
    Digest::parse(text).map_err(|_| {
        let missing = format!("there is no {what} '{text}'");
        ApiError::new(StatusCode::NOT_FOUND, "not_found", &missing)
    })
}

/// What is published of the repositories that the caller reads, and where the targets stand that they
/// may publish of the others.
///
/// # Errors
/// `code_graph_busy`, `code_graph_unavailable`.
pub async fn catalogue(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Json<Catalogue>, ApiError> {
    let graphs = state.code.graphs()?;
    Ok(Json(graphs.catalog.execute(&actor).await?))
}

/// The body of `POST /v1/code/{repo}/targets/back`.
#[derive(Deserialize)]
pub struct BackBody {
    target: Target,
    /// Where the caller saw the target stand.
    expected: Pointer,
    /// The number of the generation it goes back to.
    to: u64,
}

/// Makes a target name one of its older generations, and answers where it stands then.
///
/// # Errors
/// `forbidden` for whoever may not publish the target; `not_found` for a repository that is not there or
/// is closed to the caller, and for a generation that is no longer kept; `target_moved` with where the
/// target stands in `now`.
pub async fn go_back(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<BackBody>, JsonRejection>,
) -> Result<Json<Pointer>, ApiError> {
    let graphs = state.code.graphs()?;
    let Path(repo) = path?;
    let repo = repository(&repo)?;
    let Json(BackBody {
        target,
        expected,
        to,
    }) = body?;
    let turned = graphs.go_back.execute(&actor, &repo, target, expected, to);
    Ok(Json(turned.await?))
}
