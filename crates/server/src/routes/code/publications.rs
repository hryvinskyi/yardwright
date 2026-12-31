//! Publishing a snapshot: it is announced, its packs arrive, and it is checked and published in as many
//! requests as the check takes. Each step can be sent again, and one that broke off goes on from what
//! has arrived.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use yw_code_model::digest::Digest;
use yw_code_model::publication::{AskedKind, NewPublication};
use yw_code_model::reader::Page;
use yw_code_team::{PublicationView, PublishState};
use yw_domain::repo::RepoId;

use super::{named, repository};
use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;
use crate::views::Done;

/// The repository and the publication of it that a path names.
fn publication(
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<(RepoId, Digest), ApiError> {
    let Path((repo, id)) = path?;
    Ok((repository(&repo)?, named("publication", &id)?))
}

/// Announces a snapshot, or finds the same announcement of the caller again.
///
/// # Errors
/// `forbidden` for whoever may not publish the target, and `not_found` when they do not read the
/// repository either; `texts_off`; `invalid_publication`; `too_many_publications`.
pub async fn begin(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<NewPublication>, JsonRejection>,
) -> Result<Json<PublicationView>, ApiError> {
    let graphs = state.code.graphs()?;
    let Path(repo) = path?;
    let repo = repository(&repo)?;
    let Json(new) = body?;
    Ok(Json(graphs.begin.execute(&actor, &repo, new).await?))
}

/// The query of `GET /v1/code/{repo}/publications/{id}/missing`.
#[derive(Deserialize)]
pub struct MissingQuery {
    kind: AskedKind,
    /// The last digest of the answer before.
    after: Option<Digest>,
}

/// The digests of the facts, or of the texts, that the publication names and the server does not have.
///
/// # Errors
/// `not_found` for a publication that is not the caller's; `texts_off`; `publication_state` once it
/// ended.
pub async fn missing(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<MissingQuery>, QueryRejection>,
) -> Result<Json<Page<Digest>>, ApiError> {
    let graphs = state.code.graphs()?;
    let (repo, id) = publication(path)?;
    let Query(MissingQuery { kind, after }) = query?;
    let missing = graphs.missing.execute(&actor, &repo, id, kind, after);
    Ok(Json(missing.await?))
}

/// Checks what arrived and publishes it: `202` while the check goes on, for which the same request is
/// sent again, and `200` with what it came to.
///
/// # Errors
/// `not_found` for a publication that is not the caller's; `publication_state` for one that was given
/// up; `target_moved` when the target was published again meanwhile, with where it stands in `now`.
pub async fn publish(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<(StatusCode, Json<PublishState>), ApiError> {
    let graphs = state.code.graphs()?;
    let (repo, id) = publication(path)?;
    let came_to = graphs.publish.execute(&actor, &repo, id).await?;
    let status = match &came_to {
        PublishState::Checking => StatusCode::ACCEPTED,
        PublishState::Published { .. } | PublishState::Refused { .. } => StatusCode::OK,
    };
    Ok((status, Json(came_to)))
}

/// Gives a publication up.
///
/// # Errors
/// `not_found` for a publication that is not the caller's; `publication_state` for one that ended
/// otherwise.
pub async fn abandon(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Json<Done>, ApiError> {
    let graphs = state.code.graphs()?;
    let (repo, id) = publication(path)?;
    graphs.abandon.execute(&actor, &repo, id).await?;
    Ok(Json(Done {}))
}
