//! Conditions of compilation.

use serde::{Deserialize, Serialize};

/// A condition under which a part of the text belongs to the program, as the text writes it but for
/// its spacing.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Condition(String);

impl Condition {
    /// A condition by its text. White space goes where nothing needs it, and becomes one space
    /// between two words. Inside a literal every character is kept.
    pub fn of(text: &str) -> Self {
        let mut kept = String::with_capacity(text.len());
        let mut literal = None;
        let mut escaped = false;
        let mut spaced = false;
        for letter in text.chars() {
            if let Some(quote) = literal {
                kept.push(letter);
                if !escaped && letter == quote {
                    literal = None;
                }
                escaped = !escaped && letter == '\\';
                continue;
            }
            if letter.is_whitespace() {
                spaced = true;
                continue;
            }
            if spaced && is_word(letter) && kept.chars().next_back().is_some_and(is_word) {
                kept.push(' ');
            }
            spaced = false;
            kept.push(letter);
            if matches!(letter, '"' | '\'') {
                literal = Some(letter);
            }
        }
        Self(kept)
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}
