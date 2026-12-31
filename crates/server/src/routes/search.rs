//! `GET /v1/search`: the items of the project a phrase finds, by their words and, with a model, by
//! their meaning.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_domain::item::Summary;
use yw_search::{MOST_HITS, MeaningUsed, SearchError, SearchHit};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_required};
use crate::http::AppState;
use crate::views::items::{LIST_ANSWER_LIMIT, SimilarItemView, bytes_of};
use crate::views::reply;

/// How many items a search answers when it does not say.
const DEFAULT_HITS: usize = 5;

/// The query of `GET /v1/search`.
#[derive(Deserialize)]
pub struct SearchQuery {
    q: Option<String>,
    limit: Option<String>,
}

#[derive(Serialize)]
struct SearchAnswerView {
    /// The items found, best match first.
    items: Vec<SimilarItemView>,
    /// `on` when they were matched by meaning as well as by words, `off` when no model is set.
    meaning: &'static str,
    /// Whether the answer holds fewer items than were found, to fit its limit.
    shrunk: bool,
}

/// The items the phrase `q` finds, best first: `limit` of them (1 to 10, 5 when absent), each
/// with its state and the start of its summary, in at most 16 KiB; an answer that would be larger
/// holds fewer items and says `shrunk: true`. `meaning` says whether the items were matched by
/// meaning too.
///
/// # Errors
/// `invalid_request` naming `q` when it is missing or blank, or `limit` outside 1 to 10;
/// `unauthorized` for a member no longer in the project; `internal` when the store or the model
/// fails.
pub async fn search(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<SearchQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let Query(query) = query?;
    let phrase = parse_required("q", query.q.as_deref(), phrase)?;
    let limit = match query.limit.as_deref() {
        None => DEFAULT_HITS,
        Some(text) => parse("limit", text, hits)?,
    };
    let found = state
        .search
        .execute(&actor, &phrase, limit)
        .await
        .map_err(failed)?;
    let mut answer = SearchAnswerView {
        items: found.hits.into_iter().map(view).collect(),
        meaning: match found.meaning {
            MeaningUsed::On => "on",
            MeaningUsed::Off => "off",
        },
        shrunk: false,
    };
    while answer.items.len() > 1 && bytes_of(&answer) > LIST_ANSWER_LIMIT {
        answer.items.pop();
        answer.shrunk = true;
    }
    Ok(reply(StatusCode::OK, &answer))
}

/// A phrase that holds something to search for.
fn phrase(text: &str) -> Result<String, &'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("a search needs words to look for");
    }
    Ok(trimmed.to_owned())
}

/// How many items to answer: 1 to [`MOST_HITS`].
fn hits(text: &str) -> Result<usize, &'static str> {
    text.trim()
        .parse::<usize>()
        .ok()
        .filter(|count| (1..=MOST_HITS).contains(count))
        .ok_or("a search answers 1 to 10 items")
}

/// The view of one item found.
fn view(hit: SearchHit) -> SimilarItemView {
    SimilarItemView {
        id: hit.item,
        external_ref: hit.external_ref,
        title: hit.title,
        summary: Summary::start_of(hit.summary.as_str()).into_owned(),
        status: hit.status,
        stage: hit.stage,
        score: hit.score,
    }
}

/// The answer for a search that failed.
fn failed(error: SearchError) -> ApiError {
    match error {
        SearchError::Unauthorized => ApiError::unauthorized(),
        SearchError::Store(_) | SearchError::Embed(_) => {
            tracing::error!(code = error.code(), error = ?error, "a search failed");
            ApiError::internal()
        }
    }
}
