//! The text of an item the index keeps, the text its vector is made from, and when two texts share
//! enough words to be similar by their words alone.

use std::collections::BTreeSet;

use yw_app::ports::IndexedText;
use yw_domain::item::Summary;

/// The most bytes of an item's notes the index keeps.
pub const NOTES_BUDGET: usize = 4096;

/// An item's indexed text: its title, its summary, and its notes, given newest first, joined by
/// line breaks and cut at the last whole character within [`NOTES_BUDGET`] bytes.
pub(crate) fn indexed_text<'a>(
    title: &str,
    summary: &str,
    notes: impl IntoIterator<Item = &'a str>,
) -> IndexedText {
    let mut joined = String::new();
    'notes: for note in notes {
        let separator = if joined.is_empty() { "" } else { "\n" };
        for c in separator.chars().chain(note.chars()) {
            if joined.len() + c.len_utf8() > NOTES_BUDGET {
                break 'notes;
            }
            joined.push(c);
        }
    }
    IndexedText {
        title: title.to_owned(),
        summary: summary.to_owned(),
        notes: joined,
    }
}

/// The text an item is compared by, by its words and by its vector: its title, and the start of its
/// summary when it has one. A whole long summary holds half the words of nearly every title.
pub(crate) fn meaning_text(text: &IndexedText) -> String {
    if text.summary.is_empty() {
        text.title.clone()
    } else {
        format!("{}\n{}", text.title, Summary::start_of(&text.summary))
    }
}

/// The fewest letters a word has to count towards similarity: shorter words (`a`, `of`, `to`) say
/// nothing of what a text is about.
pub const SHORTEST_WORD: usize = 3;

/// The distinct words of `text` of at least [`SHORTEST_WORD`] letters, without case. A word is a
/// run of letters and digits; anything else separates words.
fn long_words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= SHORTEST_WORD)
        .map(str::to_lowercase)
        .collect()
}

/// Whether `text` holds at least half of the distinct words of `probe` that count (see
/// [`long_words`]). A probe with no such word is similar to no text.
pub(crate) fn shares_enough_words(probe: &str, text: &str) -> bool {
    let wanted = long_words(probe);
    if wanted.is_empty() {
        return false;
    }
    let shared = wanted.intersection(&long_words(text)).count();
    shared * 2 >= wanted.len()
}
