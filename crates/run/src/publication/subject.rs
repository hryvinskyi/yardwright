//! What the work is called: the line that names it, and the first line of its commit.

use yw_domain::ids::ItemId;
use yw_domain::run::story::{cut_at_word, plain_line};

use super::public::{public_title, without_directories};

/// The longest first line of a commit made for an item, in characters.
const LONGEST_SUBJECT: usize = 72;

/// The line that names the work: what the implementer calls the change, or the item's title when it
/// gave no line that everybody may read. One that names a directory in `private` where
/// [`Account::new`] would cut it out is not such a line, nor is one with a word that begins as a path
/// from the root of a machine or from a home.
///
/// [`Account::new`]: super::Account::new
pub fn work_title<'a>(said: &'a str, item: &'a str, private: &[&str]) -> &'a str {
    let line = plain_line(said);
    let names_a_place = without_directories(&line, private) != line
        || line.split(' ').any(|word| {
            word.trim_start_matches(['`', '"', '\'', '('])
                .starts_with(['/', '~'])
        });
    if names_a_place || public_title(said).is_none() {
        item
    } else {
        said
    }
}

/// The first line of the commit of work on `item`: `title`, cut at a word, where the repository
/// lets its commits say so and the title can stand there.
pub fn work_subject(item: ItemId, title: Option<&str>) -> String {
    title.and_then(public_title).map_or_else(
        || format!("Work item {item}"),
        |title| cut_at_word(&title, LONGEST_SUBJECT),
    )
}

#[cfg(test)]
#[path = "subject_tests.rs"]
mod tests;
