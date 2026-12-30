//! `GET /ui/new`: what each release of yw brought, the newest first, from the `CHANGELOG.md` the server
//! was built with. The browser keeps which release a person has read of; Now and the settings lead here
//! while the server runs a newer one.

use std::sync::LazyLock;

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;

use crate::error::ApiError;
use crate::http::AppState;
use crate::ui::markdown::{self, Folder};
use crate::ui::render::html;
use crate::ui::screen::Screen;
use crate::ui::session::PageSession;
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;

const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// What the releases brought, drawn once.
static RELEASES: LazyLock<String> =
    LazyLock::new(|| markdown::html(released(CHANGELOG), &Folder::EMPTY));

/// The page of the releases.
#[derive(Template)]
#[template(path = "screens/releases.html")]
struct ReleasesPage {
    shell: ShellView,
    /// What each brought, as HTML.
    releases: &'static str,
}

/// `GET /ui/new`: what the releases brought.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
) -> Result<Response, ApiError> {
    let (shell, _, _) = shell::load(&state, &session, Screen::Releases, &here).await?;
    let page = ReleasesPage {
        shell,
        releases: &RELEASES,
    };
    Ok(signed_page(&session, html(StatusCode::OK, &page)))
}

/// `changelog` from its first release on: what stands above it is not released, or is of the file itself.
fn released(changelog: &str) -> &str {
    let names_release = |rest: &str| {
        rest.strip_prefix("\n## ")
            .is_some_and(|name| name.starts_with(|first: char| first.is_ascii_digit()))
    };
    changelog
        .match_indices("\n## ")
        .map(|(at, _)| changelog.split_at(at).1)
        .find(|rest| names_release(rest))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::released;

    #[test]
    fn what_is_not_released_yet_is_not_told() {
        let of = |above: &str| {
            format!("# Changes\n\nWords.\n{above}\n## 0.2.0\n- Two\n\n## 0.1.0\n- One\n")
        };
        let told = "\n## 0.2.0\n- Two\n\n## 0.1.0\n- One\n";
        assert_eq!(released(&of("\n## Unreleased\n- Three\n")), told);
        assert_eq!(released(&of("")), told);
        assert_eq!(released("# Changes\n\n## Unreleased\n- One\n"), "");
    }
}
