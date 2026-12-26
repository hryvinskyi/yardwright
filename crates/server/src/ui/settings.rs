//! `GET /ui/settings`: how the pages look, which key sends what is typed and what calls the viewer,
//! all of it kept by their browser, and what their machines that listen are set to. A script draws it,
//! as the browser alone knows the first and the machines tell the last (`GET /ui/api/run-control`).

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;

use crate::error::ApiError;
use crate::http::AppState;
use crate::ui::render::html;
use crate::ui::session::PageSession;
use crate::ui::shell::{self, Here, Screen, ShellView};
use crate::ui::signed_page;

/// The page of the settings.
#[derive(Template)]
#[template(path = "screens/settings.html")]
struct SettingsPage {
    shell: ShellView,
}

/// `GET /ui/settings`: the settings.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
) -> Result<Response, ApiError> {
    let (shell, _, _) = shell::load(&state, &session, Screen::Settings, &here).await?;
    Ok(signed_page(
        &session,
        html(StatusCode::OK, &SettingsPage { shell }),
    ))
}
