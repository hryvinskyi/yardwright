//! `GET /ui/kanban` and `GET /ui/kanban/items/{id}`: the board, and the board with the window of one
//! item open over it, which `…/runs/{run}` opens at what a run did and `…/runs/{run}/agents/{helper}`
//! at what a helper of that run did, `…/runs/{run}/sessions/{session}` both of them in one session of the
//! run alone. These are drawn by a script, not by the server: the page carries the frame and an empty
//! board, and the script reads the board (`GET /ui/api/kanban`) and an item
//! (`GET /ui/api/kanban/items/{id}`) as JSON, and changes them through the browser's door to the
//! API ([`crate::ui::api`]).
//!
//! The board shows what the other screens show: the claims, the queue with its order, and what was
//! completed lately, or longer ago while its check waits for a person. The columns are the server's
//! answer to how far each item got.

mod areas;
mod cards;
mod forms;
mod impact;
mod runs;

use std::collections::{BTreeMap, BTreeSet};

use askama::Template;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use time::Duration;

use yw_app::error::Missing;
use yw_app::paging::{Page, PageSize};
use yw_app::use_cases::{ItemListQuery, StatusView};
use yw_app::{Actor, AppError};
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::item::{ExternalRef, ItemState, Severity, Stage};
use yw_domain::run::order::ItemDigest;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{item_in_path, run_in_path};
use crate::http::AppState;
use crate::ui::item::view::ItemPageView;
use crate::ui::item::{self, Around};
use crate::ui::kanban::areas::{TakenArea, taken};
use crate::ui::kanban::cards::{Card, Reading, askers, cards, cut, places_of, waiting_after_qa};
use crate::ui::kanban::forms::Forms;
use crate::ui::kanban::runs::RunView;
use crate::ui::links::{LinkContext, Place, places};
use crate::ui::queue::listing::listed;
use crate::ui::render::html;
use crate::ui::screen::Screen;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;
use crate::views::reply;

pub use impact::impact;

/// How far back the board lists what was completed.
const HISTORY: Duration = Duration::days(14);

/// The page of the board.
#[derive(Template)]
#[template(path = "screens/kanban.html")]
struct KanbanPage {
    shell: ShellView,
    /// The item whose window the address opens.
    open: Option<ItemId>,
}

/// `GET /ui/kanban`: the board.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
) -> Result<Response, ApiError> {
    draw(&state, &session, &here, StatusCode::OK, None).await
}

/// `GET /ui/kanban/items/{id}`: the board with an item's window open. An address that names no item
/// of the project answers `404` with the board all the same, as the other screens do.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn inspect(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let id = path
        .ok()
        .and_then(|Path(segment)| item_in_path(&segment).ok());
    let found = match id {
        Some(id) => match state.app.get_item.execute(session.actor(), id).await {
            Ok(_) => true,
            Err(AppError::NotFound(_)) => false,
            Err(error) => return Err(error.into()),
        },
        None => false,
    };
    let status = if found {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };
    draw(&state, &session, &here, status, id).await
}

/// What the address of a run in the window of its item names; a session of the run, a helper
/// of it or a file it changed beside them is for the script to look for.
#[derive(Deserialize)]
pub struct RunPath {
    id: String,
    run: String,
}

/// `GET /ui/kanban/items/{id}/runs/{run}`, `…/agents/{helper}`, `…/sessions/{session}`,
/// `…/sessions/{session}/agents/{helper}`, `…/changes`, `…/changes/{file}`, `…/output` and
/// `…/output/{number}`: the board with what a run did open in the window of its item. An address that
/// names no run of the item answers `404` with the board all the same.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn run(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
    path: Result<Path<RunPath>, PathRejection>,
) -> Result<Response, ApiError> {
    let named = path.ok().and_then(|Path(RunPath { id, run })| {
        Some((item_in_path(&id).ok()?, run_in_path(&run).ok()?))
    });
    let (id, found) = match named {
        Some((id, run)) => {
            let of_item = BTreeSet::from([id]);
            let runs = state
                .app
                .reported_runs
                .on_items(session.actor(), &of_item)
                .await?;
            (Some(id), runs.iter().any(|named| named.run.run == run))
        }
        None => (None, false),
    };
    let status = if found {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };
    draw(&state, &session, &here, status, id).await
}

async fn draw(
    state: &AppState,
    session: &UiSession,
    here: &Here,
    status: StatusCode,
    open: Option<ItemId>,
) -> Result<Response, ApiError> {
    let (shell, _, _) = shell::load(state, session, Screen::Kanban, here).await?;
    Ok(signed_page(
        session,
        html(status, &KanbanPage { shell, open }),
    ))
}

/// The answer of `GET /ui/api/kanban`.
#[derive(Serialize)]
struct Board {
    /// The handle of the member looking.
    me: Handle,
    /// Whether anything can be changed: not in a project that moved to another server or is to be
    /// deleted.
    writable: bool,
    /// How many days back the completed items go.
    history_days: i64,
    /// Whether the oldest completed in those days are left out, because there are too many.
    history_cut: bool,
    /// What the forms are drawn from.
    forms: Forms,
    /// The areas a claim the member makes does not simply get.
    taken: Vec<TakenArea>,
    /// The cards.
    cards: Vec<Card>,
}

/// `GET /ui/api/kanban`: the board as the script draws it.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn board(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let me = state.app.me.execute(&actor).await?;
    let status = state.app.status.execute(&actor).await?;
    let held = held(&state, &actor).await?;
    let now = state.clock.now();
    let list_completed = &state.app.list_completed;
    let mut completed = list_completed.execute(&actor, now - HISTORY).await?;
    let history_cut = cut(&completed);
    completed.extend(list_completed.left_to_a_person(&actor).await?);
    let questions = state.app.run_questions.list(&actor).await?;
    let asking = state
        .app
        .run_questions
        .holds(&actor, &askers(&held))
        .await?;
    let mut shown: BTreeSet<ItemId> = (status.live.iter().chain(&status.stale))
        .map(|held| held.claim.claim.item)
        .chain(listed(&status).map(|entry| entry.item.id))
        .collect();
    let mut with_runs = shown.clone();
    shown.extend(completed.iter().map(|completed| completed.item.item.id));
    let qa = state.app.qa_outcomes.on_items(&actor, &shown).await?;
    with_runs.extend(waiting_after_qa(&qa));
    let runs = state.app.reported_runs.on_items(&actor, &with_runs).await?;
    let answered = state.app.answered_items.among(&actor, &runs).await?;
    let subtasks = state.app.subtasks.execute(&actor, &shown).await?;
    let reports = state.app.item_reports.on_items(&actor, &shown).await?;
    let labels = state.app.labels.list(&actor).await?;
    let links = LinkContext::new(
        me.settings.clone(),
        state.ref_schemes.clone(),
        state.forges.clone(),
        on_the_board(&status).into_iter().chain(
            subtasks
                .parents
                .values()
                .map(|parent| (parent.id, parent.external_ref.clone(), Place::Kanban)),
        ),
    );
    let cards = cards(&Reading {
        viewer: &me.member.handle,
        status: &status,
        held: &held,
        questions: &questions,
        qa: &qa,
        runs: &runs,
        answered: &answered,
        asking: &asking,
        completed: &completed,
        subtasks: &subtasks,
        reports: &reports,
        places: &places_of(&status),
        links: &links,
        now,
    });
    let board = Board {
        writable: me.closed.is_none(),
        history_days: HISTORY.whole_days(),
        history_cut,
        forms: Forms::of(&me.settings, labels),
        taken: taken(&status, &me.member.handle, &links),
        cards,
        me: me.member.handle,
    };
    Ok(reply(StatusCode::OK, &board))
}

/// The items somebody holds, with their stages and holds, by id.
///
/// # Errors
/// The answer for the use case's failure.
async fn held(state: &AppState, actor: &Actor) -> Result<BTreeMap<ItemId, ItemState>, ApiError> {
    let query = ItemListQuery {
        stages: BTreeSet::from([Stage::Claimed, Stage::InReview, Stage::ReadyForQa]),
        ..ItemListQuery::default()
    };
    let size = PageSize::new(PageSize::MAX).unwrap_or_default();
    let mut found = BTreeMap::new();
    let mut page = Page::first(size);
    loop {
        let read = state
            .app
            .list_items
            .page(actor, query.clone(), page)
            .await?;
        found.extend(
            read.items
                .into_iter()
                .map(|item| (item.state.id, item.state)),
        );
        match read.next {
            Some(next) => page = Page::after(next, size),
            None => return Ok(found),
        }
    }
}

/// Every item the status shows, placed on the board.
fn on_the_board(status: &StatusView) -> Vec<(ItemId, Option<ExternalRef>, Place)> {
    places(status)
        .into_iter()
        .map(|(id, reference, _)| (id, reference, Place::Kanban))
        .collect()
}

/// The answer of `GET /ui/api/kanban/items/{id}`.
#[derive(Serialize)]
struct Item {
    id: ItemId,
    /// What it says to do, as a digest: whoever asks for a run of it names the one they read.
    digest: ItemDigest,
    /// Whether the member looking follows it.
    following: bool,
    /// What a member may change, as it is stored.
    fields: Fields,
    /// What the item's page shows.
    page: ItemPageView,
    /// The managed runs that work or worked on it, the one started last first.
    runs: Vec<RunView>,
}

/// The fields of an item a form edits, as they are stored.
#[derive(Serialize)]
struct Fields {
    title: String,
    priority: u8,
    severity: Option<Severity>,
    module: Option<String>,
    environment: Option<String>,
    work_type: Option<String>,
    summary: String,
}

impl Fields {
    fn of(state: &ItemState) -> Self {
        Self {
            title: state.title.as_str().to_owned(),
            priority: state.priority.get(),
            severity: state.severity,
            module: state.module.as_ref().map(|name| name.as_str().to_owned()),
            environment: state
                .environment
                .as_ref()
                .map(|name| name.as_str().to_owned()),
            work_type: state
                .work_type
                .as_ref()
                .map(|name| name.as_str().to_owned()),
            summary: state.summary.as_str().to_owned(),
        }
    }
}

/// `GET /ui/api/kanban/items/{id}`: what the window of an item shows, its links to other items
/// leading to their windows.
///
/// # Errors
/// `not_found` for an address that names no item of the project; the answer for a use case's
/// failure.
pub async fn item(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(segment) = path?;
    let id = item_in_path(&segment)?;
    let me = state.app.me.execute(&actor).await?;
    let status = state.app.status.execute(&actor).await?;
    let around = Around {
        viewer: &me.member.handle,
        settings: &me.settings,
        related: Place::Kanban,
        places: on_the_board(&status),
        now: state.clock.now(),
    };
    let shown = item::show(&state, &actor, id, None, around)
        .await?
        .ok_or_else(|| ApiError::from(AppError::NotFound(Missing::Item(id))))?;
    let now = state.clock.now();
    let runs = state.app.reported_runs.on_item(&actor, id).await?;
    let links = LinkContext::new(
        me.settings.clone(),
        state.ref_schemes.clone(),
        state.forges.clone(),
        [],
    );
    let answer = Item {
        id,
        digest: shown.digest,
        runs: runs::shown(&runs, &me.member.handle, &links, now),
        following: shown.following,
        fields: Fields::of(&shown.state),
        page: shown.view,
    };
    Ok(reply(StatusCode::OK, &answer))
}
