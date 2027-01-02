//! The documents of a project under `/v1/knowledge`: listed, read in any version, and what two people made of one
//! place of them. [`changes`] has what changes them, and [`finding`] what finds them.
//!
//! A document is named by its `path`, also by one that it has left, or by its `id`. Every route refuses an
//! integration before it reads the request, and answers `knowledge_off` in a project without a knowledge base.

pub mod changes;
pub mod finding;

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::records::{DocumentAt, DocumentFilter};
use yw_domain::document::{DocumentPath, DocumentRole};
use yw_domain::ids::{ConflictId, DocumentId, VersionId};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{conflict_in_path, parse, record_in_field};
use crate::file_answer::{Served, serve};
use crate::http::AppState;
use crate::views::documents::{
    DocumentAsOfView, DocumentView, ListedConflictView, ParagraphView, VersionView,
};
use crate::views::reply;

/// The most documents, versions and conflicts that one answer lists. A conflict comes with its texts.
const MOST_LISTED: u32 = 1000;
const MOST_VERSIONS: u32 = 100;
const MOST_CONFLICTS: u32 = 100;

/// The document that `path` or `id` names, if one of them does.
fn named(path: Option<&str>, id: Option<u64>) -> Result<Option<DocumentAt>, ApiError> {
    match (path, id) {
        (Some(path), None) => {
            let path = parse("path", path, DocumentPath::parse)?;
            Ok(Some(DocumentAt::Path(path)))
        }
        (None, Some(id)) => {
            let id = record_in_field("id", id, DocumentId)?;
            Ok(Some(DocumentAt::Id(id)))
        }
        (None, None) => Ok(None),
        (Some(_), Some(_)) => {
            let rule = "a document is named by its path or by its id, not by both";
            Err(ApiError::invalid_field("id", &rule))
        }
    }
}

/// The document that has to be named.
fn document_at(path: Option<&str>, id: Option<u64>) -> Result<DocumentAt, ApiError> {
    named(path, id)?.ok_or_else(|| ApiError::missing_field("path"))
}

fn version_in(field: &str, number: Option<u64>) -> Result<Option<VersionId>, ApiError> {
    let version = number.map(|number| record_in_field(field, number, VersionId));
    version.transpose()
}

/// How many rows were asked for, `most` when nobody says.
fn rows(asked: Option<u32>, most: u32) -> Result<u32, ApiError> {
    let asked = asked.unwrap_or(most);
    if (1..=most).contains(&asked) {
        return Ok(asked);
    }
    let rule = format!("a limit is a whole number from 1 to {most}");
    Err(ApiError::invalid_field("limit", &rule))
}

/// The query of `GET /v1/knowledge/documents`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    folder: Option<String>,
    #[serde(default)]
    removed: bool,
    after: Option<u64>,
    limit: Option<u32>,
}

#[derive(Serialize)]
struct ListAnswer {
    /// The documents in the order of their ids, each with its latest version.
    documents: Vec<DocumentAsOfView>,
    /// What `after` has to say for the next ones; left out when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<DocumentId>,
}

/// Lists the documents, those below `folder` or all, and with `removed` those that are removed instead: at most
/// `limit`, from 1 to 1000, which is what it is when absent.
///
/// # Errors
/// `forbidden`, `knowledge_off`; `invalid_request` naming `folder`, `after` or `limit`.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let folder = query.folder.as_deref();
    let filter = DocumentFilter {
        folder: folder
            .map(|folder| parse("folder", folder, DocumentPath::parse))
            .transpose()?,
        removed: query.removed,
    };
    let after = query.after;
    let after = after.map(|after| record_in_field("after", after, DocumentId));
    let most = rows(query.limit, MOST_LISTED)?;
    let read = &state.app.read_documents;
    let found = read.list(&actor, &filter, after.transpose()?, most).await?;
    let answer = ListAnswer {
        documents: found.rows.into_iter().map(DocumentAsOfView::of).collect(),
        next: found.next,
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The query of `GET /v1/knowledge/document` and of its content.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionQuery {
    path: Option<String>,
    id: Option<u64>,
    version: Option<u64>,
}

#[derive(Serialize)]
struct FactsAnswer {
    #[serde(flatten)]
    at: DocumentAsOfView,
    /// What the document is to the project now: `living`, `decision` or `journal`.
    role: DocumentRole,
}

/// What is known of a document, a removed one too, in its latest version or in `version`.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id` or `version`;
/// `version_elsewhere` for a version of another document.
pub async fn facts(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<VersionQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let at = document_at(query.path.as_deref(), query.id)?;
    let version = version_in("version", query.version)?;
    let facts = state.app.read_documents.facts(&actor, &at, version).await?;
    let answer = FactsAnswer {
        at: DocumentAsOfView::of(facts.at),
        role: facts.role,
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// What a document holds, byte by byte, always as a file to save. The header `yw-version` tells the version and
/// `yw-sha256` the digest of the content.
///
/// # Errors
/// As [`facts`]; `document_removed` for a removed document without `version`; `text_erased`;
/// `too_many_downloads` when no turn came.
pub async fn content(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<VersionQuery>, QueryRejection>,
    asked: HeaderMap,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let at = document_at(query.path.as_deref(), query.id)?;
    let version = version_in("version", query.version)?;
    let read = &state.app.read_documents;
    let version = read.version(&actor, &at, version).await?;
    let served = Served::version(actor.project, &version);
    let content = read.content(&actor, &version);
    let mut answer = serve(&state.files, &actor, &served, &asked, content).await?;
    let headers = answer.headers_mut();
    headers.insert(
        HeaderName::from_static("yw-version"),
        HeaderValue::from(version.id.0),
    );
    let digest = version.content.as_ref().map(ToString::to_string);
    if let Some(digest) = digest.and_then(|digest| HeaderValue::from_str(&digest).ok()) {
        headers.insert(HeaderName::from_static("yw-sha256"), digest);
    }
    Ok(answer)
}

/// The query of `GET /v1/knowledge/document/paragraphs`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParagraphsQuery {
    path: Option<String>,
    id: Option<u64>,
    #[serde(default)]
    skip: usize,
}

#[derive(Serialize)]
struct ParagraphsAnswer<'p> {
    document: DocumentView,
    paragraphs: Vec<ParagraphView<'p>>,
    /// How many paragraphs follow these.
    left_out: usize,
}

/// The paragraphs of a note as it is now, without the first `skip`: as many as one answer holds.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path` or `id`; `document_removed`;
/// `not_a_note`.
pub async fn paragraphs(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<ParagraphsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let at = document_at(query.path.as_deref(), query.id)?;
    let read = &state.app.read_documents;
    let found = read.paragraphs(&actor, &at, query.skip).await?;
    let paragraphs = found.shown.paragraphs.iter().map(ParagraphView::of);
    let answer = ParagraphsAnswer {
        document: DocumentView::of(found.document),
        paragraphs: paragraphs.collect(),
        left_out: found.shown.left_out,
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The query of `GET /v1/knowledge/document/history`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryQuery {
    path: Option<String>,
    id: Option<u64>,
    before: Option<u64>,
    limit: Option<u32>,
}

#[derive(Serialize)]
struct HistoryAnswer {
    document: DocumentView,
    /// The versions, the latest first.
    versions: Vec<VersionView>,
    /// What `before` has to say for the earlier ones; left out when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<VersionId>,
}

/// The versions of a document, a removed one too, the latest first: at most `limit`, from 1 to 100, which is what
/// it is when absent.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `invalid_request` naming `path`, `id`, `before` or `limit`.
pub async fn history(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let at = document_at(query.path.as_deref(), query.id)?;
    let before = version_in("before", query.before)?;
    let most = rows(query.limit, MOST_VERSIONS)?;
    let read = &state.app.read_documents;
    let history = read.history(&actor, &at, before, most).await?;
    let versions = history.versions;
    let answer = HistoryAnswer {
        document: DocumentView::of(history.document),
        versions: versions.rows.into_iter().map(VersionView::of).collect(),
        next: versions.next,
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The query of `GET /v1/knowledge/conflicts`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConflictsQuery {
    path: Option<String>,
    id: Option<u64>,
    #[serde(default)]
    settled: bool,
    after: Option<u64>,
    limit: Option<u32>,
}

#[derive(Serialize)]
struct ConflictsAnswer {
    /// The conflicts in the order in which they appeared.
    conflicts: Vec<ListedConflictView>,
    /// What `after` has to say for the next ones; left out when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<ConflictId>,
}

/// Lists the open conflicts, those of the document that is named or of all, and with `settled` the settled ones
/// too: at most `limit`, from 1 to 100, which is what it is when absent, and fewer when their texts are long.
///
/// # Errors
/// `forbidden`, `knowledge_off`; `not_found` for the document; `invalid_request` naming `path`, `id`, `after` or
/// `limit`.
pub async fn conflicts(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<ConflictsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let at = named(query.path.as_deref(), query.id)?;
    let after = query.after;
    let after = after.map(|after| record_in_field("after", after, ConflictId));
    let after = after.transpose()?;
    let most = rows(query.limit, MOST_CONFLICTS)?;
    let read = &state.app.read_documents;
    let found = read.conflicts(&actor, at.as_ref(), query.settled, after, most);
    let found = found.await?;
    let answer = ConflictsAnswer {
        conflicts: found.rows.into_iter().map(ListedConflictView::of).collect(),
        next: found.next,
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The edition of an open conflict that is not in the document, as a file to save.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `not_found`; `conflict_settled`; `too_many_downloads` when no turn came.
pub async fn edition(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    asked: HeaderMap,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(id) = path?;
    let id = conflict_in_path(&id)?;
    let (path, edition) = state.app.read_documents.other_edition(&actor, id).await?;
    let served = Served::edition(actor.project, id, &path);
    let content = async { Ok(edition) };
    serve(&state.files, &actor, &served, &asked, content).await
}
