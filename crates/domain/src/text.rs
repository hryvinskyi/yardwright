//! Character rules shared by the validated text types of this crate.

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
}
