//! `GET /ui/candidates` and `GET /ui/candidates/{number}`: the candidates that were proposed for approval —
//! those that wait for the viewer, the other open ones, then those that closed — and one of them beside the
//! list, with all that somebody who decides on it looks at.
//!
//! The forms beside it are posted to the addresses of [`deciding`].
//!
//! The number is that of the proposal. What it proposes never changes, so whoever decides on a page decides
//! on what that page showed. A segment that is no number, or names no proposal of the project, answers `404`
//! with the list and an inspector that says so.
//!
//! The list shows the last of those that closed; `all=1` shows as many as the server lists.

mod compared;
mod deciding;
mod inspector;
mod list;
mod place;
mod published;
mod publishing;

use askama::Template;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_app::error::AppError;
use yw_domain::ids::ProposalId;

use crate::error::ApiError;
use crate::fields::proposal_in_path;
use crate::http::AppState;
use crate::ui::candidates::inspector::InspectorView;
use crate::ui::candidates::list::{ListView, Showing};
use crate::ui::render::html;
use crate::ui::screen::Screen;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;

pub use deciding::{approve, decline, give_up, withdraw};
pub(super) use list::address_of;
pub(super) use published::published;

#[derive(Template)]
#[template(path = "screens/candidates.html")]
struct CandidatesPage {
    shell: ShellView,
    list: ListView,
    inspector: Inspector,
}

/// What the inspector shows.
enum Inspector {
    /// Nothing selected.
    Hint,
    /// A proposal.
    Proposal(Box<InspectorView>),
    /// An address that names no proposal of the project.
    Gone,
}

/// Which proposal an address selects.
enum Selected {
    Nothing,
    Proposal(ProposalId),
    /// A segment that is no number of a proposal.
    Unreadable,
}

/// The query of the list's address as it arrives.
#[derive(Debug, Default, Deserialize)]
pub struct RawQuery {
    all: Option<String>,
}

/// The page with nothing selected.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn list(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
    query: Result<Query<RawQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    render(&state, &session, &here, shows_all(query), Selected::Nothing).await
}

/// The page with a proposal selected.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn inspect(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<RawQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let selected = path
        .ok()
        .and_then(|Path(segment)| proposal_in_path(&segment).ok())
        .map_or(Selected::Unreadable, Selected::Proposal);
    render(&state, &session, &here, shows_all(query), selected).await
}

/// Whether the address asks for every row; one that does not read asks for the first of them.
fn shows_all(query: Result<Query<RawQuery>, QueryRejection>) -> bool {
    let query = query.map(|Query(raw)| raw).unwrap_or_default();
    query.all.as_deref() == Some("1")
}

/// The page in its frame: `200`, or `404` when the address selects no proposal.
async fn render(
    state: &AppState,
    session: &UiSession,
    here: &Here,
    is_all: bool,
    selected: Selected,
) -> Result<Response, ApiError> {
    let actor = session.actor();
    actor.require_person()?;
    let (shell, loaded, links) = shell::load(state, session, Screen::Candidates, here).await?;
    let showing = |current| Showing { is_all, current };
    let (inspector, status, current) = match selected {
        Selected::Nothing => (Inspector::Hint, StatusCode::OK, None),
        Selected::Unreadable => (Inspector::Gone, StatusCode::NOT_FOUND, None),
        Selected::Proposal(id) => match state.app.proposals.show(actor, id).await {
            Ok(shown) => {
                let view = InspectorView::of(shown, &links, showing(Some(id)), loaded.now);
                let view = Inspector::Proposal(Box::new(view));
                (view, StatusCode::OK, Some(id))
            }
            Err(AppError::NotFound(_)) => (Inspector::Gone, StatusCode::NOT_FOUND, None),
            Err(error) => return Err(error.into()),
        },
    };
    let showing = showing(current);
    let overview = (state.app.proposals)
        .overview(actor, showing.most_closed())
        .await?;
    let page = CandidatesPage {
        list: ListView::of(overview, showing, loaded.now),
        shell,
        inspector,
    };
    Ok(signed_page(session, html(status, &page)))
}
