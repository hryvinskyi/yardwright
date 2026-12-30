//! The words that a name is made of, and what a word of a question finds among them.

/// The endings that a word of a question is searched without, in the order they are tried.
const ENDINGS: [&str; 5] = ["ing", "ies", "es", "ed", "s"];

/// The fewest letters by which words are found that begin with them.
const LEAST_BEGINNING: usize = 4;

/// What a word of a question finds among the words of names, in upper and lower case alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sought<'w> {
    /// Every word that begins so.
    Beginning(&'w str),
    /// This word only.
    Whole(&'w str),
}

/// What a word of a question finds: `reconnects` every word that begins with `reconnect`, and a word
/// of three letters itself. An ending is cut only where a beginning is left that is long enough.
pub fn sought(word: &str) -> Sought<'_> {
    if !is_beginning(word) {
        return Sought::Whole(word);
    }
    let mut stems = ENDINGS.iter().filter_map(|ending| without(word, ending));
    let stem = stems.find(|stem| is_beginning(stem));
    Sought::Beginning(stem.unwrap_or(word))
}

fn is_beginning(text: &str) -> bool {
    text.chars()
        .filter(|letter| letter.is_alphanumeric())
        .count()
        >= LEAST_BEGINNING
}

/// A word without this ending; none when it ends otherwise.
fn without<'w>(word: &'w str, ending: &str) -> Option<&'w str> {
    let length = word.len().checked_sub(ending.len())?;
    let (stem, last) = word.split_at_checked(length)?;
    last.eq_ignore_ascii_case(ending).then_some(stem)
}

/// The words of a name, as they are written in it: `enabledDirs` has `enabled` and `Dirs`, and so
/// has `enabled_Dirs`.
pub fn words_in(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut letters = name.chars().peekable();
    let mut before = None;
    while let Some(letter) = letters.next() {
        if !letter.is_alphanumeric() {
            words.extend(take(&mut word));
            before = None;
            continue;
        }
        let begins = letter.is_uppercase()
            && before.is_some_and(|before: char| {
                // `aB` and the `S` of `HTTPServer` begin a word.
                !before.is_uppercase() || letters.peek().is_some_and(|next| next.is_lowercase())
            });
        if begins {
            words.extend(take(&mut word));
        }
        word.push(letter);
        before = Some(letter);
    }
    words.extend(take(&mut word));
    words
}

fn take(word: &mut String) -> Option<String> {
    (!word.is_empty()).then(|| std::mem::take(word))
}
