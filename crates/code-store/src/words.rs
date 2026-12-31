//! The words by which declarations are searched.

use yw_code_model::names::{Sought, sought, words_in};

/// Stands behind every name, path and word that begins alike: its code point is no character.
pub(crate) const LAST: &str = "\u{10FFFF}";

/// The words of a name, and the name itself where it has several: `enabledDirs` gives
/// `enabled Dirs enabledDirs`. Upper and lower case are made alike by the index.
pub(crate) fn words_of(name: &str) -> String {
    let mut words = words_in(name);
    if words.first().is_none_or(|first| first != name) {
        words.push(name.to_owned());
    }
    words.join(" ")
}

/// The word that stands for a shelf in the index.
pub(crate) fn shelf_word(shelf: i64) -> String {
    format!("s{shelf}")
}

/// A word of a question as the index is asked about it.
pub(crate) struct Asked {
    /// What finds the declarations of a shelf that hold it.
    pub(crate) query: String,
    /// The first of the words of the index that it finds, and the last one that there could be. Where
    /// the index makes letters alike in another way, or reads several words in it, there is none between
    /// them.
    pub(crate) first: String,
    pub(crate) last: String,
}

impl Asked {
    /// None when the word has no letter and no digit. It is quoted, so that nothing in it is read as a
    /// query.
    pub(crate) fn of(shelf: i64, word: &str) -> Option<Self> {
        if !word
            .chars()
            .any(|letter| letter.is_alphanumeric() || letter == '_')
        {
            return None;
        }
        let (quoted, first, end) = match sought(word) {
            // The star behind the quotes asks for all that begins so.
            Sought::Beginning(stem) => (format!("{}*", quote(stem)), stem.to_lowercase(), LAST),
            Sought::Whole(word) => (quote(word), word.to_lowercase(), ""),
        };
        Some(Self {
            query: format!(
                "shelf : \"{}\" AND {{name holders kind}} : ({quoted})",
                shelf_word(shelf)
            ),
            last: format!("{first}{end}"),
            first,
        })
    }
}

fn quote(word: &str) -> String {
    format!("\"{}\"", word.replace('\0', " ").replace('"', "\"\""))
}
