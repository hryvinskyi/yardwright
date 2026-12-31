//! `GET /ui/settings`: who the viewer is for the project; how the pages look, which key sends what is
//! typed and what calls the viewer, all of it kept by their browser; and what their machines that listen
//! are set to. A script draws it, as the browser alone knows the second and the machines tell the last
//! (`GET /ui/api/run-control`). The first it reads from the page, and with it where the operator takes
//! reports of problems with yw and whether members sign in by mail.

use std::sync::Arc;

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use time::format_description::well_known::Rfc3339;

use yw_app::use_cases::MeView;
use yw_domain::member::Role;

use crate::error::ApiError;
use crate::http::AppState;
use crate::ui::render::html;
use crate::ui::screen::Screen;
use crate::ui::session::PageSession;
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;

/// Who the viewer is for the project, as the page's script reads it.
struct You {
    name: String,
    handle: String,
    role: &'static str,
    project: String,
    /// Their GitHub login, where the project knows one.
    github: Option<String>,
    /// When they joined, in RFC 3339. The script words it: the day depends on the viewer's zone, and
    /// on the offset it had then.
    since: String,
}

impl You {
    fn of(me: &MeView) -> Self {
        let member = &me.member;
        Self {
            name: member.display_name.to_string(),
            handle: member.handle.to_string(),
            role: match member.role {
                Role::Admin => "admin",
                Role::Member => "member",
                Role::Importer => "importer",
            },
            project: me.project.slug.to_string(),
            github: member.external_login.as_ref().map(ToString::to_string),
            since: member.created_at.format(&Rfc3339).unwrap_or_default(),
        }
    }
}

/// The page of the settings.
#[derive(Template)]
#[template(path = "screens/settings.html")]
struct SettingsPage {
    shell: ShellView,
    you: You,
    /// Where the operator takes reports of problems with yw, when they do.
    support: Option<Arc<str>>,
    /// Whether members can sign in by mail here.
    offers_mail: bool,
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
    let (shell, loaded, _) = shell::load(&state, &session, Screen::Settings, &here).await?;
    let you = You::of(&loaded.me);
    let support = state.support_url.clone();
    let page = SettingsPage {
        shell,
        you,
        support,
        offers_mail: state.app.sign_in_by_mail.is_offered(),
    };
    Ok(signed_page(&session, html(StatusCode::OK, &page)))
}
