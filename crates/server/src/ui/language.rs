//! The language of an answer, and what the texts of the pages are in it. The code and the templates hold
//! the English text, and each other language a table of its own by it. A text that a table lacks does not
//! compile, so a text that changed in English asks for its translation anew.
//!
//! The language belongs to the request that is answered, and every text of the answer reads it from there.

mod amounts;
mod events;
mod reasons;
mod ukrainian;

use std::fmt;

use axum::extract::Request;
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;

use crate::ui::assets::BUNDLE;
use crate::ui::cookies;

pub use amounts::{Amount, size_words};
pub use events::event_words;
pub use reasons::{granted_because, lands_first_because};

/// The cookie that names the language of the pages, `uk` for Ukrainian.
pub const LANGUAGE_COOKIE: &str = "yw_language";

/// The texts of a language that is not English.
pub struct Table {
    /// Each text beside the English one it stands for, a list for each part of the pages.
    pub texts: &'static [&'static [(&'static str, &'static str)]],
    /// Texts with an amount, by the English one for many: for one, for a few and for many.
    pub counted: &'static [(&'static str, [&'static str; 3])],
}

pub const UKRAINIAN: Table = ukrainian::TABLE;

tokio::task_local! {
    static OF_THE_REQUEST: Language;
}

/// Answers a request in the language that its cookie names.
pub async fn answer(request: Request, next: Next) -> Response {
    let language = Language::of(request.headers());
    OF_THE_REQUEST.scope(language, next.run(request)).await
}

/// A language the pages are drawn in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Ukrainian,
}

impl Language {
    /// What the request's cookie says; any other value, or none, means English.
    fn of(headers: &HeaderMap) -> Self {
        match cookies::read(headers, LANGUAGE_COOKIE) {
            Some("uk") => Self::Ukrainian,
            _ => Self::English,
        }
    }

    /// The language of the request that is being answered; English outside of one.
    pub fn now() -> Self {
        OF_THE_REQUEST
            .try_with(|language| *language)
            .unwrap_or_default()
    }

    /// Its name in the page, for the browser and for screen readers.
    pub fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Ukrainian => "uk",
        }
    }

    /// The modules with the texts of the scripts; English has none. The browser finds them only once a script
    /// that needs them runs, unless the page names each of them.
    pub fn scripts(self) -> impl Iterator<Item = &'static str> {
        let texts = format!("texts-{}", self.tag());
        BUNDLE
            .iter()
            .map(|(name, _)| *name)
            .filter(move |name| name.starts_with(&texts))
    }

    /// The text of this language among those of all.
    pub fn pick(self, english: &'static str, ukrainian: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Ukrainian => ukrainian,
        }
    }
}

/// A text of the pages in the language of the answer, by the English one. Each `{name}` in it is filled
/// with the value given as `name = value`.
macro_rules! tr {
    ($english:literal) => {{
        const UKRAINIAN: &str =
            $crate::ui::language::translated($english, &$crate::ui::language::UKRAINIAN);
        $crate::ui::language::Language::now().pick($english, UKRAINIAN)
    }};
    ($english:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        const _: () = {
            let ukrainian =
                $crate::ui::language::translated($english, &$crate::ui::language::UKRAINIAN);
            $($crate::ui::language::check_place(&[$english, ukrainian], stringify!($name));)+
        };
        $crate::ui::language::filled(
            tr!($english),
            &[$((stringify!($name), $value.to_string())),+],
        )
    }};
}

/// A text whose English word has several meanings, with the one meant here: `tr_of!("a stage", "Open")`.
macro_rules! tr_of {
    ($about:literal, $english:literal) => {{
        const UKRAINIAN: &str = $crate::ui::language::translated(
            concat!($english, " [", $about, "]"),
            &$crate::ui::language::UKRAINIAN,
        );
        $crate::ui::language::Language::now().pick($english, UKRAINIAN)
    }};
}

/// A text with an amount: the English one for one, the English one for more, and the amount, which fills
/// `{count}`.
macro_rules! tr_count {
    ($one:literal, $many:literal, $count:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        const UKRAINIAN: [&str; 3] =
            $crate::ui::language::counted($many, &$crate::ui::language::UKRAINIAN);
        const _: () = {
            let [one, few, many] = UKRAINIAN;
            $crate::ui::language::check_place(&[$many, one, few, many], "count");
            $($crate::ui::language::check_place(&[$one, $many, one, few, many], stringify!($name));)*
        };
        $crate::ui::language::filled(
            $crate::ui::language::Amount::form(&$count, [$one, $many], UKRAINIAN),
            &[("count", $count.to_string()) $(, (stringify!($name), $value.to_string()))*],
        )
    }};
}

/// A text in pieces, for one whose places hold something that is drawn: each piece says by `is` which of
/// the places it stands for, and is written as it is otherwise.
macro_rules! tr_pieces {
    ($english:literal, $($name:ident),+ $(,)?) => {{
        const _: () = {
            let ukrainian =
                $crate::ui::language::translated($english, &$crate::ui::language::UKRAINIAN);
            $($crate::ui::language::check_place(&[$english, ukrainian], stringify!($name));)+
        };
        $crate::ui::language::pieces(tr!($english))
    }};
}

/// The text that a table holds for the English one.
pub const fn translated(english: &str, table: &Table) -> &'static str {
    let mut part = 0;
    while part < table.texts.len() {
        let texts = table.texts[part];
        let mut at = 0;
        while at < texts.len() {
            if is_same(texts[at].0.as_bytes(), english.as_bytes()) {
                return texts[at].1;
            }
            at += 1;
        }
        part += 1;
    }
    lacking(english)
}

/// The texts that a table holds for the English one with an amount.
pub const fn counted(english: &str, table: &Table) -> [&'static str; 3] {
    let mut at = 0;
    while at < table.counted.len() {
        if is_same(table.counted[at].0.as_bytes(), english.as_bytes()) {
            return table.counted[at].1;
        }
        at += 1;
    }
    lacking(english)
}

/// Stops the build at a text that a table lacks.
const fn lacking(english: &str) -> ! {
    assert!(english.is_empty(), "{}", english);
    unreachable!()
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

/// Stops the build at a text that leaves no place for the value of this name.
pub const fn check_place(texts: &[&str], name: &str) {
    let mut at = 0;
    while at < texts.len() {
        assert!(has_place(texts[at].as_bytes(), name.as_bytes()), "{}", name);
        at += 1;
    }
}

const fn has_place(text: &[u8], name: &[u8]) -> bool {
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

/// A piece of a text: words, or the place of a value.
#[derive(Debug, Clone, Copy)]
pub struct Piece {
    text: &'static str,
    is_place: bool,
}

impl Piece {
    /// Whether it is the place of the value of this name.
    pub fn is(&self, name: &str) -> bool {
        self.is_place && self.text == name
    }
}

impl fmt::Display for Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_place {
            write!(f, "{{{}}}", self.text)
        } else {
            f.write_str(self.text)
        }
    }
}

/// The words and the places of a text, in their order.
pub fn pieces(text: &'static str) -> impl Iterator<Item = Piece> {
    text.split(['{', '}'])
        .enumerate()
        .map(|(at, text)| Piece {
            text,
            is_place: at % 2 == 1,
        })
        .filter(|piece| !piece.text.is_empty())
}

/// The text with a value in each of its places.
pub fn filled(text: &'static str, values: &[(&str, String)]) -> String {
    pieces(text)
        .map(|piece| {
            (values.iter().find(|(name, _)| piece.is(name)))
                .map_or_else(|| piece.to_string(), |(_, value)| value.clone())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use yw_domain::item::FileSize;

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
    fn a_size_is_read_in_the_language_of_the_answer() {
        let sizes = [
            (1, "1 byte", "1 байт"),
            (3, "3 bytes", "3 байти"),
            (12, "12 bytes", "12 байтів"),
            (2048, "2 KB", "2 КБ"),
            (3 * 512 * 1024, "1.5 MB", "1,5 МБ"),
        ];
        for (bytes, english, ukrainian) in sizes {
            let words = || size_words(FileSize(bytes));
            assert_eq!(words(), english);
            assert_eq!(
                OF_THE_REQUEST.sync_scope(Language::Ukrainian, words),
                ukrainian
            );
        }
    }

    #[test]
    fn no_table_holds_a_text_twice() {
        let texts = UKRAINIAN.texts.iter().flat_map(|part| part.iter());
        let mut all: Vec<&str> = texts.map(|(english, _)| *english).collect();
        all.extend(UKRAINIAN.counted.iter().map(|(english, _)| *english));
        all.sort_unstable();
        let twice: Vec<_> = all.windows(2).filter(|two| two[0] == two[1]).collect();
        assert!(twice.is_empty(), "{twice:?}");
    }
}
