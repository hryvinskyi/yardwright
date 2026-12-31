//! Questions to the published graph of a repository: what stands around a definition, what a branch
//! changes and whom that reaches, and which type stands at a place.

use std::num::NonZeroU32;
use std::str::FromStr;

use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde::Deserialize;

use yw_code_model::answer::{Continuation, Exploration, TypeAnswer};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;
use yw_code_model::snapshot::Revision;
use yw_code_team::{
    Across, At, BranchImpact, ExploreAsk, ImpactAsk, MOST_BYTES, TeamAnswer, TypeAsk,
};
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;

use super::repository;
use crate::auth::Authed;
use crate::code_answer::CodeAnswer;
use crate::error::ApiError;
use crate::fields::{parse, parse_required, required};
use crate::http::AppState;

/// How many steps links are followed when a question does not say.
pub const USUAL_DEPTH: u32 = 2;

/// The most definitions of one part of an answer when a question does not say.
pub const USUAL_LIMIT: usize = 40;

/// The query of `GET /v1/code/{repo}/explore`. Every field is taken as a text, so that a refusal can name
/// the field and does not repeat what stood in it.
#[derive(Deserialize)]
pub struct ExploreQuery {
    /// The question.
    query: Option<String>,
    branch: Option<String>,
    revision: Option<String>,
    depth: Option<String>,
    limit: Option<String>,
    /// The most bytes of one part.
    bytes: Option<String>,
    /// What the part before said to go on with.
    #[serde(rename = "continue")]
    more: Option<String>,
    /// The other repositories.
    across: Option<String>,
}

/// The query of `GET /v1/code/{repo}/impact`.
#[derive(Deserialize)]
pub struct ImpactQuery {
    branch: Option<String>,
    /// Which of the revisions published on the branch.
    revision: Option<String>,
    /// The revision to compare with.
    base: Option<String>,
    depth: Option<String>,
    limit: Option<String>,
    /// The most bytes of one part.
    bytes: Option<String>,
    /// What the part before said to go on with.
    #[serde(rename = "continue")]
    more: Option<String>,
    /// The other repositories.
    across: Option<String>,
}

/// The query of `GET /v1/code/{repo}/type`.
#[derive(Deserialize)]
pub struct TypeQuery {
    /// The place, as in `src/lib.rs:12:5`.
    at: Option<String>,
    branch: Option<String>,
    revision: Option<String>,
}

/// Tells what stands around the definitions that a question names.
///
/// # Errors
/// `invalid_request` for a field that cannot be read; `not_found` for a repository that is not there or
/// is closed to the caller; `no_snapshot`; `invalid_question`; `invalid_continuation`, `scope_changed` and
/// `view_expired` when the answer cannot be gone on with; `question_stopped`; `code_graph_busy`.
pub async fn explore(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<ExploreQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Result<CodeAnswer<Json<TeamAnswer<Exploration>>>, ApiError> {
    let graphs = state.code.graphs()?;
    let Path(repo) = path?;
    let Query(query) = query?;
    let ask = ExploreAsk {
        repository: repository(&repo)?,
        at: at(query.branch.as_deref(), query.revision.as_deref())?,
        question: required("query", query.query)?,
        across: across(query.across.as_deref())?,
        depth: number("depth", query.depth.as_deref(), USUAL_DEPTH)?,
        limit: number("limit", query.limit.as_deref(), USUAL_LIMIT)?,
        bytes: bytes(query.bytes.as_deref())?,
        more: query.more.map(Continuation::from),
    };
    let told = graphs.explore.execute(&actor, ask).await?;
    Ok(CodeAnswer::new(Json(told), headers))
}

/// Tells what a branch changes, whom that reaches, and which live claims work on the same places.
///
/// # Errors
/// As [`explore`]. A branch whose base is not published is no error: the answer names what is missing.
pub async fn impact(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<ImpactQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Result<CodeAnswer<Json<BranchImpact>>, ApiError> {
    let graphs = state.code.graphs()?;
    let Path(repo) = path?;
    let Query(query) = query?;
    let revision = query.revision.as_deref();
    let base = query.base.as_deref();
    let ask = ImpactAsk {
        repository: repository(&repo)?,
        branch: parse_required("branch", query.branch.as_deref(), BranchName::parse)?,
        revision: revision
            .map(|revision| parse("revision", revision, Revision::parse))
            .transpose()?,
        base: base
            .map(|base| parse("base", base, Revision::parse))
            .transpose()?,
        across: across(query.across.as_deref())?,
        depth: number("depth", query.depth.as_deref(), USUAL_DEPTH)?,
        limit: number("limit", query.limit.as_deref(), USUAL_LIMIT)?,
        bytes: bytes(query.bytes.as_deref())?,
        more: query.more.map(Continuation::from),
    };
    let told = graphs.impact.execute(&actor, ask).await?;
    Ok(CodeAnswer::new(Json(told), headers))
}

/// Tells which type stands at a place.
///
/// # Errors
/// `invalid_request`, `not_found`, `no_snapshot`, `question_stopped` and `code_graph_busy` as
/// [`explore`]; `no_such_place` when the snapshot has no such file, or the file no such line or column.
pub async fn type_at(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<TypeQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Result<CodeAnswer<Json<TeamAnswer<TypeAnswer>>>, ApiError> {
    let graphs = state.code.graphs()?;
    let Path(repo) = path?;
    let Query(query) = query?;
    let (path, place) = parse_required("at", query.at.as_deref(), position)?;
    let ask = TypeAsk {
        repository: repository(&repo)?,
        at: at(query.branch.as_deref(), query.revision.as_deref())?,
        path,
        place,
    };
    let told = graphs.type_at.execute(&actor, ask).await?;
    Ok(CodeAnswer::new(Json(told), headers))
}

/// The state of the repository that a question names.
fn at(branch: Option<&str>, revision: Option<&str>) -> Result<At, ApiError> {
    match (branch, revision) {
        (None, None) => Ok(At::Default),
        (Some(name), None) => parse("branch", name, BranchName::parse).map(At::Branch),
        (None, Some(name)) => parse("revision", name, Revision::parse).map(At::Revision),
        (Some(_), Some(_)) => {
            let reason = "a question names a branch or a revision and not both";
            Err(ApiError::invalid_field("revision", &reason))
        }
    }
}

/// A number, or the usual one when the question has none.
fn number<T: FromStr>(field: &str, text: Option<&str>, usual: T) -> Result<T, ApiError> {
    text.map_or(Ok(usual), |text| {
        let read = |text: &str| text.parse().map_err(|_| "it is a whole number");
        parse(field, text, read)
    })
}

/// The most bytes of one part of an answer. Without a number it is as long as a part may be.
fn bytes(text: Option<&str>) -> Result<usize, ApiError> {
    let bytes = number("bytes", text, MOST_BYTES)?;
    if (1..=MOST_BYTES).contains(&bytes) {
        Ok(bytes)
    } else {
        Err(ApiError::invalid_field(
            "bytes",
            &format!("a part has from 1 to {MOST_BYTES} bytes"),
        ))
    }
}

/// The other repositories; none when the question stays in its own.
fn across(text: Option<&str>) -> Result<Option<Across>, ApiError> {
    text.map(|text| parse("across", text, others)).transpose()
}

/// Reads `all`, or the revisions of some repositories, as in `web@<commit>,docs@<commit>`.
fn others(text: &str) -> Result<Across, &'static str> {
    const FORM: &str = "write all, or repositories with the full names of their commits, each \
                        repository once, as in web@<commit>,docs@<commit>";
    let mut revisions = Across::new();
    if text == "all" {
        return Ok(revisions);
    }
    for one in text.split(',') {
        let (repo, revision) = one.split_once('@').ok_or(FORM)?;
        let repo = RepoId::parse(repo).map_err(|_| FORM)?;
        let revision = Revision::parse(revision).map_err(|_| FORM)?;
        if revisions.insert(repo, revision).is_some() {
            return Err(FORM);
        }
    }
    Ok(revisions)
}

/// Reads a place in a file, as in `src/lib.rs:12:5`. A path may hold a colon itself.
fn position(text: &str) -> Result<(RelativePath, Place), &'static str> {
    const FORM: &str = "write the place as path:line:column, as in src/lib.rs:12:5; lines and \
                        columns are counted from 1";
    let (rest, column) = text.rsplit_once(':').ok_or(FORM)?;
    let (path, line) = rest.rsplit_once(':').ok_or(FORM)?;
    let path = RelativePath::parse(path).map_err(|_| FORM)?;
    let count = |text: &str| {
        let count = text.parse().map(NonZeroU32::get);
        count.map_err(|_| FORM)
    };
    let place = Place {
        line: count(line)?,
        column: count(column)?,
    };
    Ok((path, place))
}
