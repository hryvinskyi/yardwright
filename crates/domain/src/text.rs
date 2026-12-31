//! Rules for characters and lines: those the validated text types of this crate share, and how a text
//! is told on one line and cut to a length.

use unicode_normalization::UnicodeNormalization;

/// Whether `value` is a slug: 1 to `max_len` characters, the first a lowercase ASCII letter or digit,
/// the rest lowercase ASCII letters, digits or the characters in `extra`.
pub(crate) fn is_slug(value: &str, max_len: usize, extra: &[char]) -> bool {
    let mut chars = value.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    first_ok
        && value.len() <= max_len
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || extra.contains(&c))
}

/// Whether `text` is a SHA-256 as yw writes it: 64 lowercase hexadecimal digits.
pub(crate) fn is_sha256(text: &str) -> bool {
    let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    text.len() == 64 && text.bytes().all(hex)
}

/// Whether `value` contains a control character (NUL, newline, tab, escape and the like).
pub(crate) fn has_control(value: &str) -> bool {
    value.chars().any(char::is_control)
}

/// `text` without the blank space at both ends, when that is 1 to `most` characters with no control
/// characters but line breaks and tabs.
pub(crate) fn written(text: &str, most: usize) -> Option<&str> {
    let text = text.trim();
    let control = |c: char| c.is_control() && !matches!(c, '\n' | '\t');
    (!text.is_empty() && text.chars().count() <= most && !text.chars().any(control)).then_some(text)
}

/// Whether `c` breaks a line without being a control character, or is not shown to a reader at
/// all: the line and paragraph separators, the interlinear annotation marks, and every code point
/// Unicode makes default-ignorable (the bidirectional marks, embeddings, overrides and isolates,
/// the zero-width and invisible formatting characters, the fillers, the variation selectors and
/// the tag characters).
pub(crate) const fn hides_or_breaks(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{034f}'
            | '\u{061c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// `text` without the characters that [`hides_or_breaks`] names. Those that are blank space stay, for
/// they part two words.
pub(crate) fn without_hidden(text: &str) -> String {
    text.chars()
        .filter(|&c| c.is_whitespace() || !hides_or_breaks(c))
        .collect()
}

/// The words of `text` on one line, cut to `max_chars`; `None` when it says nothing.
pub(crate) fn one_line(text: &str, max_chars: usize) -> Option<String> {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let line: String = words.join(" ").chars().take(max_chars).collect();
    let line = line.trim_end();
    (!line.is_empty()).then(|| line.to_owned())
}

/// The words of `line`, which single spaces part, as far as they fit in `most` characters. A word
/// that is longer than `most` by itself is cut between two characters.
pub fn cut_at_word(line: &str, most: usize) -> String {
    let mut cut = String::new();
    let mut left = most;
    for word in line.split(' ') {
        let space = usize::from(!cut.is_empty());
        let long = word.chars().count();
        let fits = left.saturating_sub(space);
        if fits == 0 || long > fits && long <= most {
            break;
        }
        if space > 0 {
            cut.push(' ');
        }
        cut.extend(word.chars().take(fits));
        if long > fits {
            break;
        }
        left = fits - long;
    }
    cut
}

/// The words of `text` on one line, without the characters that a reader would not see; empty when it
/// says nothing.
pub fn plain_line(text: &str) -> String {
    one_line(&without_hidden(text), usize::MAX).unwrap_or_default()
}

/// `text` without the characters that a reader would not see, or that do something to the place where it is
/// shown. Its line breaks and tabs stay; a line or paragraph separator is a line break.
pub fn seen_text(text: &str) -> String {
    let text = without_hidden(text).replace(['\u{2028}', '\u{2029}'], "\n");
    let is_seen = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    text.chars().filter(is_seen).collect()
}

/// `text` as it is compared with another that may be written in another way: its capital letters are
/// small ones, a letter and the mark after it are the one sign they are written as, where there is
/// one, and blank space inside it is one space. So texts that read the same are the same.
pub fn as_it_reads(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase().nfc().collect()
}

/// `text` on one line of at most `most` characters, with a mark at its end where something is
/// missing; `None` when it says nothing.
pub(crate) fn shortened(text: &str, most: usize) -> Option<String> {
    let line = plain_line(text);
    if line.chars().count() > most {
        return Some(format!("{}…", cut_at_word(&line, most.saturating_sub(1))));
    }
    (!line.is_empty()).then_some(line)
}

/// Implements the conversions every validated string type of this crate shares, given that the type
/// is a tuple struct over `String` with an associated `parse(&str) -> Result<Self, $error>`.
macro_rules! string_value {
    ($type:ident, $error:ty) => {
        impl $type {
            /// The validated text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl ::std::fmt::Display for $type {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl ::std::convert::TryFrom<String> for $type {
            type Error = $error;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::parse(&value)
            }
        }

        impl ::std::convert::From<$type> for String {
            fn from(value: $type) -> String {
                value.0
            }
        }

        impl ::std::str::FromStr for $type {
            type Err = $error;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::parse(value)
            }
        }
    };
}

pub(crate) use string_value;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_rules() {
        let cases: &[(&str, bool)] = &[
            ("a", true),
            ("a-b", true),
            ("0a", true),
            ("", false),
            ("-a", false),
            ("A", false),
            ("a_b", false),
            ("abcd", true),
            ("abcde", false),
        ];
        for (value, expected) in cases {
            assert_eq!(is_slug(value, 4, &['-']), *expected, "{value:?}");
        }
    }

    #[test]
    fn control_characters_are_detected() {
        assert!(has_control("a\u{0}b"));
        assert!(has_control("a\nb"));
        assert!(!has_control("a b"));
    }

    #[test]
    fn a_line_is_cut_between_two_words_and_a_word_that_is_too_long_between_two_characters() {
        for (line, most, cut) in [
            ("one two three", 7, "one two"),
            ("one two three", 6, "one"),
            ("éééé", 3, "ééé"),
            ("yw éééééé", 5, "yw éé"),
            ("yw éééééé", 3, "yw"),
            ("yw éééé", 4, "yw"),
        ] {
            assert_eq!(cut_at_word(line, most), cut, "{line:?} at {most}");
        }
    }
}
