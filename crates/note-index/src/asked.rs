//! What a question is made of: its words, and the names among them.

use std::collections::BTreeSet;

/// The most words of a question that are looked for.
const MOST_WORDS: usize = 200;

/// A question of more words than this asks about something, even when names stand in it.
const MOST_NAMES: usize = 3;

/// What of a question is looked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    /// Each word once, as a phrase of the full-text search.
    pub(crate) words: Vec<String>,
    /// The names, when the question is nothing but names: each as a phrase of its parts.
    pub(crate) names: Vec<String>,
}

impl Asked {
    pub(crate) fn of(question: &str) -> Self {
        let mut seen = BTreeSet::new();
        let words = parts(question)
            .filter(|word| word.chars().nth(1).is_some() || word.chars().all(char::is_numeric))
            .filter(|word| seen.insert(word.to_lowercase()))
            .take(MOST_WORDS)
            .map(phrase)
            .collect();
        let names = names_of(question).into_iter();
        let names = names.map(|name| phrase(&parts(name).collect::<Vec<_>>().join(" ")));
        Self {
            words,
            names: names.collect(),
        }
    }
}

/// The names of a question that is nothing but names, as they are written in it; none for any other question.
pub fn names_of(question: &str) -> Vec<&str> {
    let words: Vec<&str> = question.split_whitespace().collect();
    if words.len() > MOST_NAMES {
        return Vec::new();
    }
    let words = words.into_iter().map(bare);
    words.filter(|word| is_name(word)).collect()
}

/// A word without the signs around it.
fn bare(word: &str) -> &str {
    word.trim_matches(|sign: char| !sign.is_alphanumeric() && sign != '_')
}

/// The words as the full-text search takes a text apart.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|sign: char| !sign.is_alphanumeric())
        .filter(|part| !part.is_empty())
}

/// Quoted, a word is never read as an operator of the full-text search.
fn phrase(words: &str) -> String {
    format!("\"{words}\"")
}

/// Whether a word is written as names of code, of files and of settings are: `some_name`, `SomeName`,
/// `Some::name`, `some/file.rs`.
fn is_name(word: &str) -> bool {
    let signs: Vec<char> = word.chars().collect();
    signs.windows(2).any(|pair| {
        matches!(pair, [first, second] if first.is_lowercase() && second.is_uppercase())
    }) || signs.windows(3).any(|three| {
        matches!(three, [before, sign, after]
            if before.is_alphanumeric() && matches!(sign, '/' | '.' | ':' | '_' | '\\') && after.is_alphanumeric())
    }) || word.contains("::")
}

#[cfg(test)]
mod tests {
    use super::{Asked, names_of};

    #[test]
    fn names_are_looked_for_only_in_a_question_of_names() {
        for name in [
            "SomeName",
            "some_name",
            "Some::name",
            "some/file",
            "file.rs",
            "`Some::name()`",
            "a:b",
            "A\\B",
        ] {
            assert_eq!(Asked::of(name).names.len(), 1, "{name}");
        }
        for question in [
            "word",
            "two words",
            "END.",
            "how does SomeName end its work",
            "1",
            "",
        ] {
            assert_eq!(
                Asked::of(question).names,
                Vec::<String>::new(),
                "{question}"
            );
        }
        assert_eq!(Asked::of("Some::name other").names, ["\"Some name\""]);
        assert_eq!(
            names_of("`Some::name()` _other_name"),
            ["Some::name", "_other_name"]
        );
    }

    #[test]
    fn a_word_is_looked_for_once_and_a_lone_letter_not_at_all() {
        assert_eq!(
            Asked::of("Word a word 7 w\"ord").words,
            ["\"Word\"", "\"7\"", "\"ord\""]
        );
    }
}
