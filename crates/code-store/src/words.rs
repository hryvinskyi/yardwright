//! The words by which declarations are searched.

/// The words of a name, and the name itself where it has several: `enabledDirs` gives
/// `enabled Dirs enabledDirs`. Upper and lower case are made alike by the index.
pub(crate) fn words_of(name: &str) -> String {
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
    if words.first().is_none_or(|first| first != name) {
        words.push(name.to_owned());
    }
    words.join(" ")
}

fn take(word: &mut String) -> Option<String> {
    (!word.is_empty()).then(|| std::mem::take(word))
}

/// The word that stands for a shelf in the index.
pub(crate) fn shelf_word(shelf: i64) -> String {
    format!("s{shelf}")
}

/// What finds the declarations of a shelf that hold some of the words; none when no word has a letter
/// or a digit. Each word is quoted, so that nothing in it is read as a query.
pub(crate) fn query(shelf: i64, words: &[String]) -> Option<String> {
    let quoted: Vec<String> = words
        .iter()
        .filter(|word| {
            word.chars()
                .any(|letter| letter.is_alphanumeric() || letter == '_')
        })
        .map(|word| format!("\"{}\"", word.replace('\0', " ").replace('"', "\"\"")))
        .collect();
    (!quoted.is_empty()).then(|| {
        format!(
            "shelf : \"{}\" AND {{name holders kind}} : ({})",
            shelf_word(shelf),
            quoted.join(" OR ")
        )
    })
}
