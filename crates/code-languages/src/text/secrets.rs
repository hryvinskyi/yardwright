//! Which part of a text is the value of a password, of a key or of another secret, so that none of its
//! words is told.
//!
//! No grammar of the text is known. A setting is a name, a sign and a value: `name: value`,
//! `name = value`, `<name>value</name>`. A name without a value has the settings below it, and a name in
//! brackets those up to the next such name. A name may be a value too, with the value of its own in a
//! setting beside it, as in `name: DB_PASSWORD` and `value: ...`. A private key is known by its first line, whether or not a
//! setting has it. Where it cannot be told how far a value reaches, more of the text is left out rather
//! than less.

use super::entries::Entries;
use super::lines::{depth, first_name, is_beside};
use super::settings::{
    Setting, is_in_a_section, is_secret_section, secret_setting, section, sets_something,
};

/// Reads a text line by line, and leaves the values of secrets out of it.
#[derive(Default)]
pub(super) struct Secrets {
    /// What the next line is asked for, when a value may go on there.
    open: Option<Open>,
    /// The entries that the next line may belong to.
    entries: Entries,
    /// Whether some of the value that is open was left out already.
    is_counted: bool,
    /// How many values were left out.
    pub(super) count: usize,
}

/// A value that may go on in the next line.
struct Open {
    /// How far the line of its name is indented.
    depth: usize,
    /// What the last line began and did not end.
    until: Option<Until>,
    /// What is of the value once that is ended.
    rest: Rest,
}

/// Where something ends that a line began.
enum Until {
    /// At this sign.
    Quote(&'static str),
    /// Behind the line that holds this word alone.
    Mark(String),
    /// Behind the line that ends a private key.
    Key,
    /// Behind the next line, unless that one goes on too.
    Continued,
}

/// The lines that are of a value by where they stand.
enum Rest {
    Nothing,
    /// Those before the first that is not indented further, as in a block of YAML.
    Block,
    /// The same for a name that has nothing beside it. The entries of a list may stand as far left as
    /// their name.
    Nested,
    /// Those before the first that is not indented further or has a setting of its own.
    Deeper,
    /// Those before the next section that is not indented further. Whether the name in brackets began
    /// one is sure once a setting stood below it.
    Section {
        is_sure: bool,
    },
}

/// What of a line may be told, and whether a value was left out of it that was in no line before.
pub(super) struct Told<'l> {
    pub(super) text: &'l str,
    pub(super) is_first: bool,
}

/// The signs that a quoted text begins and ends with, the longer ones first.
const QUOTES: [&str; 5] = ["\"\"\"", "'''", "\"", "'", "`"];

const KEY_BEGINS: &str = "-----BEGIN ";
const KEY_ENDS: &str = "-----END ";

impl Secrets {
    /// The part of the next line that is of no secret.
    pub(super) fn read<'l>(&mut self, line: &'l str) -> Told<'l> {
        if let Some(open) = self.open.take()
            && open.holds(line)
        {
            self.open = Some(open.behind(line));
            return Told {
                text: "",
                is_first: self.leaves_out(line),
            };
        }
        let beside = self.entries.secret_value(line);
        let (before, left_out, until, rest) = if is_secret_section(line) {
            (line, "", None, Rest::Section { is_sure: false })
        } else {
            let key = private_key(line);
            let settings = secret_setting(line).into_iter().chain(beside);
            match settings.min_by_key(|setting| setting.before.len()) {
                Some(Setting { before, value })
                    if key.is_none_or(|(outside, _)| before.len() <= outside.len()) =>
                {
                    let (until, rest) = behind_sign(before, value);
                    (before, value, until, rest)
                }
                Some(_) | None => {
                    let Some((outside, key)) = key else {
                        return Told {
                            text: line,
                            is_first: false,
                        };
                    };
                    (outside, key, goes_on(key), Rest::Nothing)
                }
            }
        };
        self.is_counted = false;
        self.open = Some(Open {
            depth: first_name(line).0,
            until,
            rest,
        });
        Told {
            text: before,
            is_first: self.leaves_out(left_out),
        }
    }

    /// Counts a value with the first of its text that could hold a word.
    fn leaves_out(&mut self, text: &str) -> bool {
        let is_first = !self.is_counted && text.contains(char::is_alphanumeric);
        self.is_counted |= is_first;
        self.count += usize::from(is_first);
        is_first
    }
}

impl Open {
    fn holds(&self, line: &str) -> bool {
        if self.until.is_some() {
            return true;
        }
        let is_deeper = depth(line) > self.depth;
        match self.rest {
            Rest::Nothing => false,
            Rest::Block => is_beside(line) || is_deeper,
            Rest::Nested => {
                let is_entry = || {
                    let entry = line.trim_start();
                    depth(line) == self.depth && (entry == "-" || entry.starts_with("- "))
                };
                is_beside(line) || is_deeper || is_entry()
            }
            Rest::Deeper => {
                line.trim().is_empty()
                    || is_deeper && !sets_something(line) && !is_secret_section(line)
            }
            Rest::Section { is_sure } => {
                let is_next = section(line).is_some() && !is_deeper;
                is_beside(line) || !is_next && (is_sure || is_in_a_section(line))
            }
        }
    }

    /// What is still open behind a line that was of the value.
    fn behind(self, line: &str) -> Self {
        let Self { depth, until, rest } = self;
        let rest = match rest {
            Rest::Section { is_sure } => Rest::Section {
                is_sure: is_sure || !is_beside(line),
            },
            Rest::Nothing | Rest::Block | Rest::Nested | Rest::Deeper => rest,
        };
        let until = match until {
            Some(Until::Quote(quote)) => match behind_quote(line, quote) {
                Some(behind) => goes_on(behind),
                None => Some(Until::Quote(quote)),
            },
            Some(Until::Mark(mark)) => {
                let is_part = |letter: char| letter.is_alphanumeric() || letter == '_';
                let word = line.trim().trim_end_matches(|letter| !is_part(letter));
                (word != mark).then_some(Until::Mark(mark))
            }
            Some(Until::Key) => (!line.contains(KEY_ENDS)).then_some(Until::Key),
            Some(Until::Continued) => goes_on(line),
            None => match rest {
                Rest::Nothing | Rest::Block => None,
                Rest::Nested | Rest::Deeper | Rest::Section { .. } if is_beside(line) => None,
                Rest::Nested | Rest::Deeper | Rest::Section { .. } => goes_on(line),
            },
        };
        Self { depth, until, rest }
    }
}

/// How a value goes on whose sign stands right behind `before`.
fn behind_sign(before: &str, value: &str) -> (Option<Until>, Rest) {
    // The setting may stand inside a quoted text, as in `"user=sender password=..."`.
    let value = match open_quote(before) {
        Some(quote) => match behind_quote(value, quote) {
            Some(rest) => rest,
            None => return (Some(Until::Quote(quote)), Rest::Deeper),
        },
        None => value,
    };
    if let Some(until) = goes_on(value) {
        return (Some(until), Rest::Deeper);
    }
    // Behind the type and the name that YAML lets a value have, and without the comment behind it.
    let mut words = value
        .split_whitespace()
        .skip_while(|word| word.starts_with(['!', '&']))
        .take_while(|word| !word.starts_with('#'))
        .peekable();
    if words.peek().is_some_and(|word| is_block(word)) {
        return (None, Rest::Block);
    }
    // A bracket alone begins what stands below.
    let has_value = words.any(|word| word.contains(char::is_alphanumeric));
    (
        None,
        if has_value {
            Rest::Deeper
        } else {
            Rest::Nested
        },
    )
}

/// The line without the private key that begins in it, and all from the beginning of the key on.
fn private_key(line: &str) -> Option<(&str, &str)> {
    line.match_indices(KEY_BEGINS).find_map(|(at, begins)| {
        let (before, key) = line.split_at_checked(at)?;
        let (label, _) = key.strip_prefix(begins)?.split_once("-----")?;
        label.contains("PRIVATE KEY").then_some((before, key))
    })
}

/// How a text says by itself that it goes on in the next line.
fn goes_on(text: &str) -> Option<Until> {
    if let Some(quote) = open_quote(text) {
        return Some(Until::Quote(quote));
    }
    if private_key(text).is_some_and(|(_, key)| !key.contains(KEY_ENDS)) {
        return Some(Until::Key);
    }
    if let Some(mark) = mark_of(text) {
        return Some(Until::Mark(mark.to_owned()));
    }
    text.trim_end().ends_with('\\').then_some(Until::Continued)
}

/// The sign of a quoted text that begins in a text and does not end there. An apostrophe inside a word
/// begins none.
fn open_quote(text: &str) -> Option<&'static str> {
    let mut rest = text;
    let mut before = None;
    while let Some(letter) = rest.chars().next() {
        let may_begin = before.is_none_or(|before: char| {
            before.is_whitespace() || matches!(before, '[' | '(' | '{' | ',' | '=' | ':' | '>')
        });
        let quote = QUOTES.into_iter().find(|quote| rest.starts_with(quote));
        if let Some(quote) = quote.filter(|_| may_begin) {
            let quoted = rest.strip_prefix(quote)?;
            let Some(behind) = behind_quote(quoted, quote) else {
                return Some(quote);
            };
            rest = behind;
            before = quote.chars().next();
        } else {
            before = Some(letter);
            rest = rest.strip_prefix(letter)?;
        }
    }
    None
}

/// What stands behind the end of a quoted text; none when it does not end here. A sign behind a
/// backslash ends nothing.
fn behind_quote<'t>(text: &'t str, quote: &str) -> Option<&'t str> {
    let mut rest = text;
    loop {
        if let Some(behind) = rest.strip_prefix(quote) {
            return Some(behind);
        }
        let mut letters = rest.chars();
        if letters.next()? == '\\' {
            letters.next();
        }
        rest = letters.as_str();
    }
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
            .is_none_or(|letter| letter.is_whitespace() || matches!(letter, '<' | '('));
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

/// Whether a word says that a block of YAML follows, as `|` and `>-` do.
fn is_block(word: &str) -> bool {
    word.strip_prefix(['|', '>'])
        .is_some_and(|how| how.chars().all(|one| matches!(one, '+' | '-' | '0'..='9')))
}
