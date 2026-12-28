//! `GET /ui/items/{id}`: an item's page, read-only — the fields and the stage, whether it is
//! published, the claim that holds it, its summary, holds, links, pull requests, branches, evidence
//! and notes, and its history a page at a time, newest first, by the cursor the API pages with.
//!
//! Everything is read through the use cases the API's item and history routes call. An address
//! whose segment does not read as a work item, or names an item the project does not have, answers
//! `404` with the whole page saying so.

mod history;
pub(in crate::ui) mod holds;
mod links;
pub(in crate::ui) mod qa;
mod relations;
pub(in crate::ui) mod view;

use askama::Template;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use time::OffsetDateTime;

use yw_app::paging::{HistoryCursor, Page, PageSize};
use yw_app::use_cases::ItemContextInput;
use yw_app::{Actor, AppError};
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::item::{ExternalRef, ItemState};
use yw_domain::run::order::ItemDigest;
use yw_domain::settings::ProjectSettings;

use crate::error::ApiError;
use crate::fields::item_in_path;
use crate::http::AppState;
use crate::ui::item::history::HistoryView;
use crate::ui::item::view::{ItemPageView, Viewer};
use crate::ui::links::{LinkContext, Place, places};
use crate::ui::render::html;
use crate::ui::screen::Screen;
use crate::ui::session::PageSession;
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;

/// The most bytes of note text the page holds.
const NOTES_BUDGET: usize = 64 * 1024;

#[derive(Template)]
#[template(path = "screens/item.html")]
struct ItemPage {
    shell: ShellView,
    body: Body,
}

/// What the page shows.
#[derive(Debug)]
enum Body {
    /// The item.
    Item(Box<ItemPageView>),
    /// That the address names no item.
    Gone,
}

/// The query of the page's address as it arrives.
#[derive(Debug, Default, Deserialize)]
pub struct RawQuery {
    cursor: Option<String>,
}

/// What a reading of one item is made against: who looks, the project's settings, the time, and where
/// the items it names have their pages.
pub(in crate::ui) struct Around<'a> {
    /// The member who looks at it.
    pub viewer: &'a Handle,
    /// The project's settings.
    pub settings: &'a ProjectSettings,
    /// The place an item it waits for or links to leads to.
    pub related: Place,
    /// The places of the other items its texts may name.
    pub places: Vec<(ItemId, Option<ExternalRef>, Place)>,
    /// The time.
    pub now: OffsetDateTime,
}

/// An item as its page shows it, with what is stored of it.
pub(in crate::ui) struct Shown {
    /// What is stored of it.
    pub state: ItemState,
    /// What it says to do, in short.
    pub digest: ItemDigest,
    /// Whether the member who looks follows it.
    pub following: bool,
    /// What its page shows.
    pub view: ItemPageView,
}

/// The item's page.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<RawQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let id = path
        .ok()
        .and_then(|Path(segment)| item_in_path(&segment).ok());
    let cursor = query
        .ok()
        .and_then(|Query(raw)| raw.cursor)
        .and_then(|text| HistoryCursor::parse(&text).ok());
    let (shell, loaded, _) = shell::load(&state, &session, Screen::Item, &here).await?;
    let around = Around {
        viewer: &loaded.me.member.handle,
        settings: &loaded.me.settings,
        related: Place::Item,
        places: places(&loaded.status),
        now: loaded.now,
    };
    let found = match id {
        Some(id) => show(&state, session.actor(), id, cursor, around).await?,
        None => None,
    };
    let (body, status) = match found {
        Some(shown) => (Body::Item(Box::new(shown.view)), StatusCode::OK),
        None => (Body::Gone, StatusCode::NOT_FOUND),
    };
    let page = ItemPage { shell, body };
    Ok(signed_page(&session, html(status, &page)))
}

/// The item `id` with the page of its history after `cursor`, or nothing when the project has no
/// such item.
///
/// # Errors
/// The answer for a use case's failure.
pub(in crate::ui) async fn show(
    state: &AppState,
    actor: &Actor,
    id: ItemId,
    cursor: Option<HistoryCursor>,
    around: Around<'_>,
) -> Result<Option<Shown>, ApiError> {
    let Some(held) = shown(state.app.get_item.execute(actor, id).await)? else {
        return Ok(None);
    };
    let context = state
        .app
        .item_context
        .execute(
            actor,
            ItemContextInput {
                item: id,
                notes_budget: NOTES_BUDGET,
            },
        )
        .await?;
    let page = match cursor {
        Some(cursor) => Page::after(cursor, PageSize::default()),
        None => Page::first(PageSize::default()),
    };
    let history = state.app.item_history.execute(actor, id, page).await?;
    let related =
        view::related(&context).map(|item| (item.id, item.external_ref.clone(), around.related));
    let links = LinkContext::new(
        around.settings.clone(),
        state.ref_schemes.clone(),
        state.forges.clone(),
        related.chain(around.places),
    );
    let history = HistoryView::of(&history, id, cursor.is_some(), around.now);
    let viewer = Viewer {
        member: actor.member,
        handle: around.viewer,
        is_admin: actor.role.is_admin(),
    };
    let labels = state.app.labels.list(actor).await?;
    let view = ItemPageView::of(&context, held.claim.as_ref(), &viewer, &links, around.now)
        .with_labels(&context.state.labels, labels)
        .with_history(history);
    Ok(Some(Shown {
        following: context.following,
        digest: context.digest()?,
        state: context.state,
        view,
    }))
}

/// What a read answered, or nothing for an item the project does not have.
///
/// # Errors
/// The answer for every other failure.
fn shown<T>(answer: Result<T, AppError>) -> Result<Option<T>, ApiError> {
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(AppError::NotFound(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
