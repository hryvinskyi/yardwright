//! Texts a member keeps for themself to put into what they write: each under a short name, by which
//! they call it.

use std::sync::LazyLock;

use regex::Regex;
use thiserror::Error;

use crate::text::{hides_or_breaks, string_value, written};

/// The name a member calls a text by: 1 to 40 letters and digits of any alphabet, `-` and `_`, in
/// lowercase. The marks some alphabets put on a letter are of the letter. With no spaces in it, whoever
/// types it after an `@` shows where it ends.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextName(String);

/// Why a text is not such a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the name of a saved text is 1 to 40 letters, digits, '-' and '_', with no spaces")]
pub struct TextNameError;

impl TextName {
    /// The most characters.
    pub const MAX_CHARS: usize = 40;

    /// Parses a name. Its capital letters become small ones first.
    ///
    /// # Errors
    /// [`TextNameError`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, TextNameError> {
        let name = value.to_lowercase();
        let fits = name.chars().count() <= Self::MAX_CHARS;
        let is_made_so = NAME.as_ref().is_ok_and(|made| made.is_match(&name));
        if fits && is_made_so && !name.contains(hides_or_breaks) {
            Ok(Self(name))
        } else {
            Err(TextNameError)
        }
    }
}

string_value!(TextName, TextNameError);

/// What a name is made of. A mark has no letter to stand on at the start, also one that counts as
/// alphabetic, as the vowel signs of many alphabets do.
static NAME: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(r"^[[\p{Alphabetic}\p{N}_-]--\p{M}][\p{Alphabetic}\p{N}\p{M}_-]*$")
});

/// The words of a saved text: 1 to 8000 characters after trimming, with no control characters but
/// line breaks and tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedWords(String);

/// Why a text is not what a member keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a saved text is 1 to 8000 characters, with no control characters but line breaks and tabs"
)]
pub struct SavedWordsError;

impl SavedWords {
    /// The most characters.
    pub const MAX_CHARS: usize = 8000;

    /// Parses the words, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`SavedWordsError`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, SavedWordsError> {
        written(text, Self::MAX_CHARS)
            .map(|text| Self(text.to_owned()))
            .ok_or(SavedWordsError)
    }
}

string_value!(SavedWords, SavedWordsError);

/// A text a member keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedText {
    /// What they call it by.
    pub name: TextName,
    /// What it puts into what they write.
    pub words: SavedWords,
}

/// The most texts a member keeps in a project.
pub const MOST_TEXTS: usize = 100;

/// What saving a text comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saving {
    /// It is kept already, just so.
    AsItIs,
    /// It is written under its name.
    Put {
        /// The name of the text whose place it takes, when that is another one.
        drop: Option<TextName>,
    },
}

/// Why a text is not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavingRefused {
    /// Another text has the name.
    NameTaken,
    /// The text it was to replace is not there.
    Gone,
    /// The member keeps as many as they may.
    Full,
}

/// What saving `said` comes to for a member who keeps `kept`, in place of the text that `instead_of`
/// names; without one it is a new text. The same saving again, after an answer that was lost, finds
/// what the first one left.
///
/// # Errors
/// [`SavingRefused`] with what is in the way.
pub fn decide_saving(
    kept: &[SavedText],
    said: &SavedText,
    instead_of: Option<&TextName>,
) -> Result<Saving, SavingRefused> {
    let of = |name: &TextName| kept.iter().find(|text| text.name == *name);
    let is_kept = |name: &&TextName| of(name).is_some();
    let taken = of(&said.name);
    let replaced = instead_of.filter(is_kept);
    let other = replaced.filter(|name| **name != said.name);
    if other.is_none() && taken == Some(said) {
        return Ok(Saving::AsItIs);
    }
    if instead_of.is_some() && replaced.is_none() {
        return Err(SavingRefused::Gone);
    }
    if taken.is_some() && replaced != Some(&said.name) {
        return Err(SavingRefused::NameTaken);
    }
    if replaced.is_none() && kept.len() >= MOST_TEXTS {
        return Err(SavingRefused::Full);
    }
    Ok(Saving::Put {
        drop: other.cloned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(value: &str) -> TextName {
        TextName::parse(value).unwrap()
    }

    fn text(called: &str, words: &str) -> SavedText {
        SavedText {
            name: name(called),
            words: SavedWords::parse(words).unwrap(),
        }
    }

    #[test]
    fn a_name_is_short_visible_and_without_spaces_in_small_letters() {
        let (most, over) = ("n".repeat(40), "n".repeat(41));
        for (value, called) in [
            ("bug-report", Some("bug-report")),
            ("Bug_Report2", Some("bug_report2")),
            ("Звіт", Some("звіт")),
            (most.as_str(), Some(most.as_str())),
            (over.as_str(), None),
            ("", None),
            ("two words", None),
            ("why?", None),
            ("a\u{3164}b", None),
            ("हिन्दी", Some("हिन्दी")),
            ("\u{93e}a", None),
        ] {
            let parsed = TextName::parse(value).ok();
            assert_eq!(parsed.as_ref().map(TextName::as_str), called, "{value:?}");
        }
    }

    #[test]
    fn words_are_trimmed_and_neither_empty_nor_too_long() {
        let (most, over) = ("w".repeat(8000), "w".repeat(8001));
        for (value, words) in [
            (" Steps,\n\texpected \n", Some("Steps,\n\texpected")),
            (most.as_str(), Some(most.as_str())),
            (over.as_str(), None),
            (" \n ", None),
            ("a\u{7}b", None),
        ] {
            let parsed = SavedWords::parse(value).ok();
            assert_eq!(parsed.as_ref().map(SavedWords::as_str), words);
        }
    }

    #[test]
    fn a_text_is_saved_over_the_one_it_names_and_over_no_other() {
        let put = |drop: Option<&str>| {
            Ok(Saving::Put {
                drop: drop.map(name),
            })
        };
        let few = vec![text("bug", "Steps"), text("tests", "Run them")];
        let mut full = few.clone();
        full.extend((full.len()..MOST_TEXTS).map(|n| text(&format!("n{n}"), "Words")));
        let last_but_one = &full[1..];
        for (what, kept, said, instead_of, comes_to) in [
            (
                "a new one",
                &few[..],
                text("why", "Say why"),
                None,
                put(None),
            ),
            (
                "the last that fits",
                last_but_one,
                text("why", "Say why"),
                None,
                put(None),
            ),
            (
                "one too many",
                &full,
                text("why", "Say why"),
                None,
                Err(SavingRefused::Full),
            ),
            (
                "a new one again",
                &full,
                text("bug", "Steps"),
                None,
                Ok(Saving::AsItIs),
            ),
            (
                "a name that is taken",
                &full,
                text("bug", "Other"),
                None,
                Err(SavingRefused::NameTaken),
            ),
            (
                "other words",
                &full,
                text("bug", "Other"),
                Some("bug"),
                put(None),
            ),
            (
                "the same words",
                &full,
                text("bug", "Steps"),
                Some("bug"),
                Ok(Saving::AsItIs),
            ),
            (
                "another name",
                &full,
                text("defect", "Steps"),
                Some("bug"),
                put(Some("bug")),
            ),
            (
                "the name of a third",
                &few,
                text("tests", "Other"),
                Some("bug"),
                Err(SavingRefused::NameTaken),
            ),
            (
                "two into one",
                &few,
                text("tests", "Run them"),
                Some("bug"),
                Err(SavingRefused::NameTaken),
            ),
            (
                "another name again",
                &few,
                text("tests", "Run them"),
                Some("gone"),
                Ok(Saving::AsItIs),
            ),
            (
                "in place of none",
                &few,
                text("tests", "Other"),
                Some("gone"),
                Err(SavingRefused::Gone),
            ),
            (
                "a name nobody has",
                &few,
                text("defect", "Steps"),
                Some("gone"),
                Err(SavingRefused::Gone),
            ),
            (
                "one that went",
                &few,
                text("gone", "Steps"),
                Some("gone"),
                Err(SavingRefused::Gone),
            ),
        ] {
            let instead_of = instead_of.map(name);
            assert_eq!(
                decide_saving(kept, &said, instead_of.as_ref()),
                comes_to,
                "{what}"
            );
        }
    }
}
