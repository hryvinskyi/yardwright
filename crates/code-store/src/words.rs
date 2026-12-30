//! The words by which declarations are searched.

use yw_code_model::names::{Sought, sought, words_in};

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

/// What finds the declarations of a shelf that hold some of the words, each by its beginning or whole;
/// none when no word has a letter or a digit. Each word is quoted, so that nothing in it is read as a
/// query.
pub(crate) fn query(shelf: i64, words: &[String]) -> Option<String> {
    let quoted: Vec<String> = words
        .iter()
        .filter(|word| {
            word.chars()
                .any(|letter| letter.is_alphanumeric() || letter == '_')
        })
        .map(|word| match sought(word) {
            // The star behind the quotes asks for all that begins so.
            Sought::Beginning(stem) => format!("{}*", quote(stem)),
            Sought::Whole(word) => quote(word),
        })
        .collect();
    (!quoted.is_empty()).then(|| {
        format!(
            "shelf : \"{}\" AND {{name holders kind}} : ({})",
            shelf_word(shelf),
            quoted.join(" OR ")
        )
    })
}

fn quote(word: &str) -> String {
    format!("\"{}\"", word.replace('\0', " ").replace('"', "\"\""))
}
