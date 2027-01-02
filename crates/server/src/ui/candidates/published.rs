//! `GET /ui/api/candidates/published`: which of some candidates were published, for a page that knows them from a
//! machine and lists only the last proposals that closed.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use yw_domain::proposal::CandidateDigest;
use yw_domain::run::candidates::CandidatesHere;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::parse;
use crate::http::AppState;

/// The query of the route.
#[derive(Deserialize)]
pub struct AmongQuery {
    /// The whole ids of the candidates, with commas between them: as many at most as a machine tells of.
    among: String,
}

/// The answer.
#[derive(Serialize)]
pub struct PublishedView {
    published: Vec<CandidateDigest>,
}

/// Tells which of the candidates were published.
///
/// # Errors
/// `invalid_request` for an id that cannot be read, or too many of them; the answer for a use case's failure.
pub async fn published(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<AmongQuery>, QueryRejection>,
) -> Result<Json<PublishedView>, ApiError> {
    let Query(AmongQuery { among }) = query?;
    let ids = among
        .split(',')
        .map(|id| parse("among", id, CandidateDigest::parse));
    let candidates: BTreeSet<CandidateDigest> = ids.collect::<Result<_, _>>()?;
    if candidates.len() > CandidatesHere::MAX_KEPT {
        let most = CandidatesHere::MAX_KEPT;
        return Err(ApiError::invalid_field(
            "among",
            &format!("holds {most} candidates at most"),
        ));
    }
    let published = state
        .app
        .proposals
        .published_among(&actor, &candidates)
        .await?;
    Ok(Json(PublishedView { published }))
}
