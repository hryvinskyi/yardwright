//! What a value opens in one line and ends in a later one: quotes, brackets, a text up to a mark, a private
//! key.

use super::kinds::Kind;

/// Where something ends that a line began.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Until {
    /// At this sign.
    Quote(&'static str),
    /// Behind the line that holds this word alone.
    Mark(String),
    /// Behind the line that ends a private key.
    Key,
    /// Behind the next line, unless that one goes on too.
    Continued,
}

/// Which braces are of a value, when no other bracket of it is open. Behind the others stands a body, as
/// that of a class or of a loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Braces {
    /// All but the one of a function that an arrow gives.
    All,
    /// Those that a value begins with or that stand right behind a type.
    OfValues,
    /// Only those that stand right behind a type.
    OfTypes,
    None,
}

/// By which rules a value is read.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reading {
    pub(super) kind: Kind,
    pub(super) braces: Braces,
    /// Whether a comma outside of all brackets ends the value.
    pub(super) ends_at_comma: bool,
}

/// How a value stands at the end of a line.
#[derive(Debug)]
pub(super) struct Carried<'t> {
    pub(super) until: Option<Until>,
    /// How many brackets are open.
    pub(super) brackets: usize,
    /// The text up to its comment; none when the value ended before the text did.
    pub(super) text: Option<&'t str>,
    /// Whether the text gives something by the sign `=`.
    pub(super) is_given: bool,
}

/// What stands around the end of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Inside {
    Nothing,
    Quote(&'static str),
    Comment,
}

/// The signs that a quoted text begins and ends with, the longer ones first.
const QUOTES: [&str; 5] = ["\"\"\"", "'''", "\"", "'", "`"];

const KEY_BEGINS: &str = "-----BEGIN ";
const KEY_ENDS: &str = "-----END ";

/// The words of a line behind which a brace begins statements.
const OF_STATEMENTS: [&str; 26] = [
    "if",
    "else",
    "for",
    "foreach",
    "while",
    "switch",
    "guard",
    "catch",
    "case",
    "def",
    "func",
    "fun",
    "fn",
    "function",
    "class",
    "struct",
    "interface",
    "enum",
    "extension",
    "protocol",
    "object",
    "trait",
    "record",
    "actor",
    "impl",
    "namespace",
];

/// Whether a line has a word behind which a brace begins statements.
pub(super) fn is_statement(text: &str) -> bool {
    let words = text.split(|letter: char| letter.is_whitespace() || letter == '(');
    words.into_iter().any(|word| OF_STATEMENTS.contains(&word))
}

/// The signs of an operator that gives nothing, the longer ones first.
const OPERATORS: [&str; 12] = [
    "===", "!==", "<=>", "==", "!=", "<=", ">=", "=>", "=~", "!~", "->", "::",
];

/// The operator that a text begins with and that gives nothing, though a part of it looks so.
pub(super) fn operator(text: &str) -> Option<&'static str> {
    OPERATORS.into_iter().find(|sign| text.starts_with(sign))
}

impl Reading {
    /// Reads a value from here to the end of the line, behind the letter `before` and with so many
    /// brackets open.
    pub(super) fn read(self, text: &str, before: Option<char>, brackets: usize) -> Carried<'_> {
        let Self {
            kind,
            mut braces,
            ends_at_comma,
        } = self;
        let has_open = brackets > 0;
        let mut open = brackets;
        let mut is_given = false;
        let mut rest = text;
        let mut last = before;
        let mut is_over = false;
        while let Some(letter) = rest.chars().next() {
            if begins_comment(rest, last, kind) {
                break;
            }
            if let Some((quote, quoted)) = quote_at(rest, last, kind) {
                if let Some(behind) = behind_quote(quoted, quote) {
                    rest = behind;
                    last = quote.chars().next();
                    continue;
                }
                if may_go_on(quote, kind) {
                    return Carried {
                        until: Some(Until::Quote(quote)),
                        brackets: open,
                        text: Some(text),
                        is_given,
                    };
                }
            }
            let mut length = letter.len_utf8();
            match letter {
                '\\' => length += rest.chars().nth(1).map_or(0, char::len_utf8),
                '(' | '[' => open += 1,
                '{' if open > 0 || is_of_value(up_to(text, rest), before, braces) => open += 1,
                ')' | ']' | '}' if open > 0 => open -= 1,
                '{' | ')' | ']' | '}' => is_over = true,
                ',' if open == 0 => is_over = ends_at_comma || has_open,
                ';' if open == 0 => is_over = kind == Kind::Program,
                _ => {
                    if let Some(sign) = operator(rest) {
                        length = sign.len();
                    } else if letter == '=' && open == 0 {
                        is_given = true;
                        if braces == Braces::OfValues {
                            braces = Braces::All;
                        }
                    }
                }
            }
            if is_over {
                break;
            }
            let Some((read, behind)) = rest.split_at_checked(length) else {
                break;
            };
            last = read.chars().next_back();
            rest = behind;
        }
        let is_continued = text.trim_end().ends_with('\\');
        let until = if is_over {
            None
        } else if private_key(text).is_some_and(|(_, key)| !key.contains(KEY_ENDS)) {
            Some(Until::Key)
        } else {
            mark_of(text).map(|mark| Until::Mark(mark.to_owned()))
        };
        Carried {
            until: until.or(is_continued.then_some(Until::Continued)),
            brackets: if is_over { 0 } else { open },
            text: (!is_over).then(|| up_to(text, rest).trim_end()),
            is_given,
        }
    }

    /// Reads the next line of a value that is open.
    pub(super) fn go_on(self, line: &str, until: Option<Until>, brackets: usize) -> Carried<'_> {
        let still = |until| Carried {
            until: Some(until),
            brackets,
            text: Some(line),
            is_given: false,
        };
        let over = |brackets| Carried {
            until: None,
            brackets,
            text: None,
            is_given: false,
        };
        match until {
            Some(Until::Quote(quote)) => match behind_quote(line, quote) {
                Some(behind) => self.read(behind, quote.chars().next(), brackets),
                None => still(Until::Quote(quote)),
            },
            Some(Until::Mark(mark)) => {
                let is_part = |letter: char| letter.is_alphanumeric() || letter == '_';
                let word = line.trim().trim_end_matches(|letter| !is_part(letter));
                if word == mark {
                    over(brackets)
                } else {
                    still(Until::Mark(mark))
                }
            }
            Some(Until::Key) if line.contains(KEY_ENDS) => over(0),
            Some(Until::Key) => still(Until::Key),
            Some(Until::Continued) | None => self.read(line, None, brackets),
        }
    }
}

/// The text without the part of it that is still to be read.
fn up_to<'t>(text: &'t str, rest: &str) -> &'t str {
    let end = text.len().saturating_sub(rest.len());
    text.split_at_checked(end).map_or(text, |(read, _)| read)
}

/// Whether the brace that follows this text is of a value.
pub(super) fn is_of_value(text: &str, before: Option<char>, braces: Braces) -> bool {
    let solid = text.trim_end();
    if solid.ends_with("=>") || solid.ends_with("->") {
        return false;
    }
    let last = solid.chars().next_back().or(before);
    let is_behind_type = solid.len() == text.len()
        && last.is_some_and(|last| last.is_alphanumeric() || matches!(last, '_' | ']' | '>'));
    let begins = last.is_none_or(|last| matches!(last, '(' | '[' | '{' | ',' | ':' | '=' | '?'));
    match braces {
        Braces::All => true,
        Braces::OfValues => begins || is_behind_type,
        Braces::OfTypes => is_behind_type,
        Braces::None => false,
    }
}

/// Whether the rest of a line is a comment that begins here.
pub(super) fn begins_comment(rest: &str, before: Option<char>, kind: Kind) -> bool {
    let is_apart = before.is_none_or(char::is_whitespace);
    match kind {
        Kind::Settings => is_apart && (rest.starts_with('#') || rest.starts_with("//")),
        Kind::Program => {
            let is_blank = |behind: &str| behind.chars().next().is_none_or(char::is_whitespace);
            rest.starts_with("//") || is_apart && rest.strip_prefix('#').is_some_and(is_blank)
        }
    }
}

/// The sign of a quoted text that begins here, and what stands behind the sign. An apostrophe inside a word
/// or behind it begins none.
pub(super) fn quote_at(
    rest: &str,
    before: Option<char>,
    kind: Kind,
) -> Option<(&'static str, &str)> {
    let is_free = before.is_none_or(|before| {
        !before.is_alphanumeric() && !matches!(before, '_' | '"' | '\'' | '`' | ')' | ']' | '}')
    });
    let mut quotes = QUOTES.into_iter();
    let (quote, quoted) = quotes.find_map(|quote| Some((quote, rest.strip_prefix(quote)?)))?;
    let begins = is_free || kind == Kind::Program && !quote.starts_with('\'');
    begins.then_some((quote, quoted))
}

/// Whether a quoted text may end in a later line. In a program the sign `'` stands around one letter or
/// a short text, and alone it is a sign of something else.
pub(super) fn may_go_on(quote: &str, kind: Kind) -> bool {
    kind == Kind::Settings || quote != "'"
}

/// What stands behind the end of a quoted text; none when it does not end here. A sign behind a
/// backslash ends nothing, and neither do two signs in a row, which stand for one.
pub(super) fn behind_quote<'t>(text: &'t str, quote: &str) -> Option<&'t str> {
    let mut rest = text;
    loop {
        if let Some(behind) = rest.strip_prefix(quote) {
            match behind.strip_prefix(quote) {
                Some(further) if quote.len() == 1 => rest = further,
                Some(_) | None => return Some(behind),
            }
            continue;
        }
        let mut letters = rest.chars();
        if letters.next()? == '\\' {
            letters.next();
        }
        rest = letters.as_str();
    }
}

/// What the end of a text of settings stands in.
pub(super) fn inside(text: &str) -> Inside {
    let mut rest = text;
    let mut last = None;
    while let Some(letter) = rest.chars().next() {
        if begins_comment(rest, last, Kind::Settings) {
            return Inside::Comment;
        }
        if let Some((quote, quoted)) = quote_at(rest, last, Kind::Settings) {
            let Some(behind) = behind_quote(quoted, quote) else {
                return Inside::Quote(quote);
            };
            rest = behind;
            last = quote.chars().next();
            continue;
        }
        let mut letters = rest.chars();
        letters.next();
        if letter == '\\' {
            letters.next();
        }
        last = Some(letter);
        rest = letters.as_str();
    }
    Inside::Nothing
}

/// The line without the private key that begins in it, and all from the beginning of the key on.
pub(super) fn private_key(line: &str) -> Option<(&str, &str)> {
    line.match_indices(KEY_BEGINS).find_map(|(at, begins)| {
        let (before, key) = line.split_at_checked(at)?;
        let (label, _) = key.strip_prefix(begins)?.split_once("-----")?;
        label.contains("PRIVATE KEY").then_some((before, key))
    })
}

/// Where a private key ends that begins with this text; none when it ends in it.
pub(super) fn end_of_key(key: &str) -> Option<Until> {
    (!key.contains(KEY_ENDS)).then_some(Until::Key)
}

/// The word that ends a text which begins in the next line, as `END` of `<<-END`. A shift of bits and the
/// writing to a stream look alike, so the word has to be in capital letters or to end the line.
fn mark_of(text: &str) -> Option<&str> {
    let is_part = |letter: char| letter.is_alphanumeric() || letter == '_';
    text.match_indices("<<").find_map(|(at, sign)| {
        let (before, rest) = text.split_at_checked(at)?;
        let begins = before
            .chars()
            .next_back()
            .is_none_or(|letter| letter.is_whitespace() || matches!(letter, '(' | '='));
        let rest = rest.strip_prefix(sign)?;
        let rest = rest.trim_start_matches(['<', '-', '~', '"', '\'']);
        let end = rest.find(|letter| !is_part(letter)).unwrap_or(rest.len());
        let (mark, behind) = rest.split_at_checked(end)?;
        let is_name = mark.chars().next().is_some_and(|first| !first.is_numeric());
        let is_loud = !mark.contains(char::is_lowercase);
        let ends = behind.trim_matches(['"', '\'']).trim().is_empty();
        (begins && is_name && (is_loud || ends)).then_some(mark)
    })
}
