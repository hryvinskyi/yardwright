//! The notes of a project found by a question, and what is around one document.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use serde::de::value::{Error as ValueError, StrDeserializer};

use yw_app::Actor;
use yw_app::records::DocumentFilter;
use yw_domain::document::{DocumentPath, DocumentRole};
use yw_knowledge::{Question, QuestionError, SearchNotesInput};

use super::{document_at, rows};
use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::parse;
use crate::http::AppState;
use crate::knowledge::Knowledge;
use crate::views::knowledge::{FoundNotesView, RelatedNotesView};
use crate::views::reply;

/// The most notes that one search answers, and how many it answers when nobody says.
const MOST_FOUND: u32 = 50;
const USUALLY_FOUND: u32 = 10;

/// The query of `GET /v1/knowledge/search`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchQuery {
    q: Option<String>,
    role: Option<String>,
    folder: Option<String>,
    limit: Option<u32>,
}

/// Finds notes by the words of `q`, by what it means and by the names in it. Each line of `q`, at most 8 of them
/// with at most 500 characters, is another way to ask the same. `role` is `living`, `decision` or `journal`;
/// `folder` leaves only what lies below it; `limit` is from 1 to 50, and 10 when absent.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `knowledge_search_unavailable`; `invalid_request` naming `q`, `role`, `folder` or
/// `limit`.
pub async fn search(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<SearchQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let asked = query.q.as_deref();
    let asked = asked.ok_or_else(|| ApiError::missing_field("q"))?;
    let role = query.role.as_deref();
    let folder = query.folder.as_deref();
    let input = SearchNotesInput {
        question: parse("q", asked, question)?,
        role: role.map(|role| parse("role", role, role_in)).transpose()?,
        folder: folder
            .map(|folder| parse("folder", folder, DocumentPath::parse))
            .transpose()?,
        most: rows(query.limit.or(Some(USUALLY_FOUND)), MOST_FOUND)? as usize,
    };
    let knowledge = knowledge(&state, &actor).await?;
    let found = knowledge.search.execute(&actor, input).await?;
    Ok(reply(StatusCode::OK, &FoundNotesView::of(found)))
}

fn question(text: &str) -> Result<Question, QuestionError> {
    let ways: Vec<String> = text.lines().map(str::to_owned).collect();
    Question::parse(&ways)
}

fn role_in(text: &str) -> Result<DocumentRole, ValueError> {
    DocumentRole::deserialize(StrDeserializer::new(text))
}

/// The query of `GET /v1/knowledge/document/related`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedQuery {
    path: Option<String>,
    id: Option<u64>,
}

/// What is around a document: what links to it, where its links lead, and what is close by its meaning.
///
/// # Errors
/// `forbidden`, `knowledge_off`, `knowledge_search_unavailable`, `not_found`, `document_removed`; `invalid_request`
/// naming `path` or `id`.
pub async fn related(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<RelatedQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let at = document_at(query.path.as_deref(), query.id)?;
    let knowledge = knowledge(&state, &actor).await?;
    let found = knowledge.related.execute(&actor, &at).await?;
    Ok(reply(StatusCode::OK, &RelatedNotesView::of(found)))
}

/// The use cases that find notes. Without them, a project that keeps none is told that, and not to have the
/// server changed.
async fn knowledge<'s>(state: &'s AppState, actor: &Actor) -> Result<&'s Knowledge, ApiError> {
    let knowledge = state.knowledge.knowledge();
    if knowledge.is_err() {
        let any = DocumentFilter {
            folder: None,
            removed: false,
        };
        state.app.read_documents.list(actor, &any, None, 1).await?;
    }
    knowledge
}
