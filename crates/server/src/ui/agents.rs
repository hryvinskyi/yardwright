//! `GET /ui/agents`: the agents at work, in their office, and the list of their runs. A script draws the
//! office from the cards of the board (`GET /ui/api/kanban`), so an agent stands where its item does, and
//! tells the viewer what their own agents do from what the runs sent (`GET /ui/api/runs/{run}/steps`). The
//! list, and the number of the runs that are new to the viewer, come from `GET /ui/api/runs`.

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;

use crate::error::ApiError;
use crate::http::AppState;
use crate::ui::render::html;
use crate::ui::screen::Screen;
use crate::ui::session::PageSession;
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;

/// The page of the agents.
#[derive(Template)]
#[template(path = "screens/agents.html")]
struct AgentsPage {
    shell: ShellView,
}

/// `GET /ui/agents`: the office, or the list of the runs.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
) -> Result<Response, ApiError> {
    let (shell, _, _) = shell::load(&state, &session, Screen::Agents, &here).await?;
    Ok(signed_page(
        &session,
        html(StatusCode::OK, &AgentsPage { shell }),
    ))
}
