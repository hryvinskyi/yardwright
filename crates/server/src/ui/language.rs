//! The language a browser wants the pages in, and what their texts are in it. The code and the templates
//! hold the English text, and each other language a table of its own by it. A text that a table lacks does
//! not compile, so a text that changed in English asks for its translation anew.

mod ukrainian;

use axum::http::HeaderMap;

use crate::ui::cookies;

pub use ukrainian::TEXTS as UKRAINIAN;

/// The cookie the script writes the language into.
pub const LANGUAGE_COOKIE: &str = "yw_language";

/// The texts of a language, each beside the English one it stands for.
pub type Texts = &'static [(&'static str, &'static str)];

/// A language the pages are drawn in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Ukrainian,
}

impl Language {
    /// What the request's cookie says; any other value, or none, means English.
    pub fn of(headers: &HeaderMap) -> Self {
        match cookies::read(headers, LANGUAGE_COOKIE) {
            Some("uk") => Self::Ukrainian,
            _ => Self::English,
        }
    }

    /// Its name in the page, for the browser and for screen readers.
    pub fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Ukrainian => "uk",
        }
    }

    /// The module with the texts of the scripts, for the browser to read ahead; English has none.
    pub fn script(self) -> Option<&'static str> {
        match self {
            Self::English => None,
            Self::Ukrainian => Some("texts-uk.js"),
        }
    }

    /// The text of this language among those of all.
    pub fn pick(self, english: &'static str, ukrainian: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Ukrainian => ukrainian,
        }
    }
}

/// A text of the pages in the language of a look, by the English one. Each `{name}` in it is filled with
/// the value given as `name = value`.
macro_rules! tr {
    ($look:expr, $english:literal) => {{
        const UKRAINIAN: &str =
            $crate::ui::language::translated($english, $crate::ui::language::UKRAINIAN);
        $look.language().pick($english, UKRAINIAN)
    }};
    ($look:expr, $english:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        const _: () = {
            let ukrainian =
                $crate::ui::language::translated($english, $crate::ui::language::UKRAINIAN);
            $(
                assert!($crate::ui::language::has_place($english, stringify!($name)));
                assert!($crate::ui::language::has_place(ukrainian, stringify!($name)));
            )+
        };
        $crate::ui::language::filled(
            tr!($look, $english),
            &[$((stringify!($name), $value.to_string())),+],
        )
    }};
}

/// What stands before and after `{name}` in a text, for a value that is drawn and not written.
macro_rules! tr_around {
    ($look:expr, $english:literal, $name:ident) => {{
        const _: () = {
            let ukrainian =
                $crate::ui::language::translated($english, $crate::ui::language::UKRAINIAN);
            assert!($crate::ui::language::has_place($english, stringify!($name)));
            assert!($crate::ui::language::has_place(
                ukrainian,
                stringify!($name)
            ));
        };
        tr!($look, $english)
            .split_once(concat!("{", stringify!($name), "}"))
            .unwrap_or_default()
    }};
}

/// The text that a table holds for the English one.
pub const fn translated(english: &str, texts: Texts) -> &'static str {
    let mut at = 0;
    while at < texts.len() && !is_same(texts[at].0.as_bytes(), english.as_bytes()) {
        at += 1;
    }
    assert!(
        at < texts.len(),
        "a language lacks this text: add it to its table"
    );
    texts[at].1
}

const fn is_same(one: &[u8], other: &[u8]) -> bool {
    one.len() == other.len() && stands_at(one, 0, other)
}

/// Whether the text has the part from this byte on.
const fn stands_at(text: &[u8], from: usize, part: &[u8]) -> bool {
    let mut at = 0;
    while at < part.len() {
        if from + at >= text.len() || text[from + at] != part[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether the text leaves a place for the value of this name.
pub const fn has_place(text: &str, name: &str) -> bool {
    let (text, name) = (text.as_bytes(), name.as_bytes());
    let mut at = 0;
    while at < text.len() {
        if text[at] == b'{'
            && stands_at(text, at + 1, name)
            && stands_at(text, at + 1 + name.len(), b"}")
        {
            return true;
        }
        at += 1;
    }
    false
}

/// The text with a value in each of its places.
pub fn filled(text: &str, values: &[(&str, String)]) -> String {
    text.split(['{', '}'])
        .enumerate()
        .map(|(at, piece)| {
            let value = values
                .iter()
                .find(|(name, _)| at % 2 == 1 && *name == piece);
            value.map_or(piece, |(_, value)| value.as_str())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_goes_into_its_place_as_it_is() {
        let values = [("who", "{host}".to_owned()), ("host", "build".to_owned())];
        assert_eq!(
            filled("{who} on {host}: who", &values),
            "{host} on build: who"
        );
    }

    #[test]
    fn no_table_holds_a_text_twice() {
        for (at, (english, _)) in UKRAINIAN.iter().enumerate() {
            let again = UKRAINIAN
                .iter()
                .skip(at + 1)
                .any(|(other, _)| other == english);
            assert!(!again, "{english}");
        }
    }
}
