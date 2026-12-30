//! The words that a name is made of.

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
