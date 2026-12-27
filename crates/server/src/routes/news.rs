//! Which items a member follows, and the news of what others did to them.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::Actor;
use yw_app::use_cases::{MOST_LISTED, NewsEntry};
use yw_domain::handle::Handle;
use yw_domain::ids::EventId;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{event_in_body, parse, switch};
use crate::http::AppState;
use crate::routes::item_work::path_item;
use crate::views::{EventView, ItemNameView, reply};

#[derive(Serialize)]
struct FollowAnswer {
    /// Whether the caller follows the item now.
    following: bool,
}

/// Makes the caller follow the item: what others do to it from now on is news to them.
///
/// # Errors
/// `forbidden` for an integration; `not_found`.
pub async fn follow(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    set_following(&state, &actor, path, true).await
}

/// Ends the caller's follow of the item. Nothing but [`follow`] begins it again.
///
/// # Errors
/// As [`follow`].
pub async fn unfollow(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    set_following(&state, &actor, path, false).await
}

async fn set_following(
    state: &AppState,
    actor: &Actor,
    path: Result<Path<String>, PathRejection>,
    following: bool,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let follows = &state.app.follow_item;
    follows.execute(actor, item, following).await?;
    Ok(reply(StatusCode::OK, &FollowAnswer { following }))
}

/// The query of `GET /v1/news`.
#[derive(Deserialize)]
pub struct NewsQuery {
    unread: Option<String>,
}

#[derive(Serialize)]
struct NewsAnswer {
    news: Vec<NewsView>,
    /// The newest event of the project when the list was read; `null` when there is none.
    through: Option<EventId>,
    /// Whether there is older news than these.
    more: bool,
}

#[derive(Serialize)]
struct NewsView {
    /// What happened.
    event: EventView,
    /// Who did it; `null` for what a merge, the tracker or yw itself did.
    by: Option<Handle>,
    /// The item the caller follows.
    item: ItemNameView,
    /// The other item the event names, when it names one.
    other: Option<ItemNameView>,
    /// Whether the caller read it.
    read: bool,
}

impl NewsView {
    fn of(entry: NewsEntry) -> Self {
        Self {
            event: EventView::of(entry.event),
            by: entry.by,
            item: ItemNameView::of(entry.item),
            other: entry.other.map(ItemNameView::of),
            read: entry.read,
        }
    }
}

/// Lists what others did to the items the caller follows since they began to, newest first, a
/// hundred at most; with `unread=true`, only what they have not read.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for an `unread` that is no switch;
/// `invalid_query` for a malformed query string.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<NewsQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let Query(query) = query?;
    let unread = (query.unread.as_deref())
        .map(|text| parse("unread", text, switch))
        .transpose()?;
    let list = (state.app.news)
        .list(&actor, unread.unwrap_or_default())
        .await?;
    Ok(reply(
        StatusCode::OK,
        &NewsAnswer {
            news: list.news.into_iter().map(NewsView::of).collect(),
            through: list.through,
            more: list.more,
        },
    ))
}

/// The body of `POST /v1/news/read`: `through`, or `events`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadBody {
    through: Option<u64>,
    events: Option<Vec<u64>>,
}

#[derive(Serialize)]
struct ReadAnswer {}

/// The pieces of news that a request names in `events`, no more than a list holds. `number` reads each.
///
/// # Errors
/// [`ApiError::invalid_field`] for more of them, and for a number no event can have.
pub(crate) fn news_events<T>(
    events: Vec<T>,
    number: impl Fn(T) -> Result<u64, ApiError>,
) -> Result<BTreeSet<EventId>, ApiError> {
    if events.len() > MOST_LISTED {
        let rule = format!("at most {MOST_LISTED} are marked at once");
        return Err(ApiError::invalid_field("events", &rule));
    }
    (events.into_iter())
        .map(|event| event_in_body("events", number(event)?))
        .collect()
}

/// Marks news as read: everything up to the event `through`, which a list names, or the `events`
/// alone. Neither an event that is no news to the caller nor one that did not happen yet is marked.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a body that gives both, or neither, for
/// more events than a list holds, and for a number no event can have.
pub async fn read(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<ReadBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body?;
    let news = &state.app.news;
    match (body.through, body.events) {
        (Some(through), None) => {
            let through = event_in_body("through", through)?;
            news.read_through(&actor, through).await?;
        }
        (None, Some(events)) => {
            news.open(&actor, news_events(events, Ok)?).await?;
        }
        _ => {
            return Err(ApiError::invalid_field(
                "through",
                &"send either `through` or `events`",
            ));
        }
    }
    Ok(reply(StatusCode::OK, &ReadAnswer {}))
}
