//! How a browser wants the pages drawn: in light or dark colours, with the rail folded to a strip, and in
//! which language. The page's script records each in a cookie of its own, so a page comes right from its
//! first frame, the sign-in page too. Any other value, or none, means that nothing was chosen: the colours
//! then follow the system.

use axum::http::HeaderMap;

use crate::ui::cookies;
use crate::ui::language::Language;

/// The cookie the script writes the colours into.
pub const THEME_COOKIE: &str = "yw_theme";

/// The cookie the script writes the folded rail into.
pub const RAIL_COOKIE: &str = "yw_rail";

/// The colours a person chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Theme {
    Light,
    Dark,
}

/// How a browser wants the pages drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    theme: Option<Theme>,
    rail_folded: bool,
    language: Language,
}

impl Look {
    /// What the request's cookies say.
    pub fn of(headers: &HeaderMap) -> Self {
        Self {
            theme: match cookies::read(headers, THEME_COOKIE) {
                Some("light") => Some(Theme::Light),
                Some("dark") => Some(Theme::Dark),
                _ => None,
            },
            rail_folded: cookies::read(headers, RAIL_COOKIE) == Some("folded"),
            language: Language::of(headers),
        }
    }

    /// The name of the colours chosen, as the stylesheet knows them; none when they follow the system.
    pub fn theme(&self) -> Option<&'static str> {
        self.theme.map(|theme| match theme {
            Theme::Light => "light",
            Theme::Dark => "dark",
        })
    }

    /// The colour schemes the page is drawn in, for the browser to paint with before the stylesheet.
    pub fn color_scheme(&self) -> &'static str {
        self.theme().unwrap_or("light dark")
    }

    /// The language the page is drawn in.
    pub fn language(&self) -> Language {
        self.language
    }

    /// Whether the rail is folded to a strip.
    pub fn rail_folded(&self) -> bool {
        self.rail_folded
    }
}
