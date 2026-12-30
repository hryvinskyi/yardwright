//! `GET /ui/help` and `GET /ui/help/{name}`: how the pages are used, told on a few short pages. Their
//! texts are the files of `docs/guide`, which the server is built with and which read as well on GitHub.

use std::sync::LazyLock;

use askama::Template;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use crate::error::ApiError;
use crate::http::AppState;
use crate::ui::markdown;
use crate::ui::render::html;
use crate::ui::screen::Screen;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::shell::{self, Here, ShellView};
use crate::ui::signed_page;

/// The page that leads to the others.
const CONTENTS: &str = include_str!("../../../../docs/guide/README.md");

/// The other pages, in the order they are offered: the name of the file without its ending, and its text.
const TEXTS: [(&str, &str); 1] = [("runs", include_str!("../../../../docs/guide/runs.md"))];

/// A page of the help.
struct Guide {
    title: &'static str,
    /// What stands under the title, as HTML.
    body: String,
}

static CONTENTS_DRAWN: LazyLock<Guide> = LazyLock::new(|| Guide::of(CONTENTS));

static PAGES: LazyLock<Vec<(&'static str, Guide)>> = LazyLock::new(|| {
    let drawn = |(name, text)| (name, Guide::of(text));
    TEXTS.into_iter().map(drawn).collect()
});

impl Guide {
    /// The page of `text`, which begins with its title.
    fn of(text: &'static str) -> Self {
        let (title, body) = text.split_once('\n').unwrap_or((text, ""));
        Self {
            title: title.trim_start_matches("# "),
            body: markdown::html(body, page_of),
        }
    }
}

/// The address of the page that shows `file` of the guide.
fn page_of(file: &str) -> Option<String> {
    let name = file.strip_suffix(".md")?;
    let is_shown = TEXTS.iter().any(|(shown, _)| *shown == name);
    is_shown.then(|| address(name))
}

fn address(name: &str) -> String {
    format!("{}/{name}", Screen::Help.path())
}

/// A page of the help, or its contents.
#[derive(Template)]
#[template(path = "screens/help.html")]
struct HelpPage {
    shell: ShellView,
    guide: &'static Guide,
    /// The other pages, on each of them.
    beside: Vec<Link>,
    /// Whether the address names no page, so the contents are shown in its place.
    is_missing: bool,
}

/// A link to a page of the help.
struct Link {
    title: &'static str,
    href: String,
    is_current: bool,
}

/// `GET /ui/help`: what the help tells of.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn contents(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
) -> Result<Response, ApiError> {
    answer(&state, &session, &here, None, false).await
}

/// `GET /ui/help/{name}`: a page of the help. An address that names none answers `404` with the contents.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let found = path
        .ok()
        .and_then(|Path(asked)| PAGES.iter().find(|(name, _)| *name == asked));
    answer(&state, &session, &here, found, found.is_none()).await
}

async fn answer(
    state: &AppState,
    session: &UiSession,
    here: &Here,
    shown: Option<&'static (&'static str, Guide)>,
    is_missing: bool,
) -> Result<Response, ApiError> {
    let (shell, _, _) = shell::load(state, session, Screen::Help, here).await?;
    let beside = shown.map_or_else(Vec::new, |(current, _)| {
        let link = |(name, guide): &'static (&'static str, Guide)| Link {
            title: guide.title,
            href: address(name),
            is_current: name == current,
        };
        PAGES.iter().map(link).collect()
    });
    let page = HelpPage {
        shell,
        guide: shown.map_or(&CONTENTS_DRAWN, |(_, guide)| guide),
        beside,
        is_missing,
    };
    let status = if is_missing {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::OK
    };
    Ok(signed_page(session, html(status, &page)))
}

#[cfg(test)]
mod tests {
    use super::{CONTENTS_DRAWN, PAGES, address};

    #[test]
    fn the_contents_lead_to_every_page() {
        for (name, guide) in PAGES.iter() {
            let link = format!(r#"<a href="{}">{}</a>"#, address(name), guide.title);
            assert!(CONTENTS_DRAWN.body.contains(&link), "{link}");
        }
    }

    #[test]
    fn no_link_of_the_help_is_left_as_text() {
        let all = PAGES.iter().map(|(_, guide)| guide);
        for guide in all.chain([&*CONTENTS_DRAWN]) {
            assert!(
                !guide.body.contains("]("),
                "{}: {}",
                guide.title,
                guide.body
            );
        }
    }
}
