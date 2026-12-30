//! How far the value of a secret reaches in a file of settings. A word that speaks of a secret may be
//! followed by its value with a sign or without one, so that all behind it on the line is left out.
//!
//! A name with a sign and no value has the settings below it, and a name in brackets those up to the next
//! such name.

use super::carried::{Braces, Carried, Inside, Reading, Until, behind_quote, inside};
use super::kinds::Kind;
use super::lines::{depth, first_name, is_beside};
use super::names::{first_secret_name, speaks_of_a_secret};
use super::settings::{is_secret_section, own_text, section, sets_something};

/// A value that may go on in the next line.
pub(super) struct Open {
    /// How far the line of its name is indented.
    depth: usize,
    /// What the last line began and did not end.
    until: Option<Until>,
    /// How many brackets the value has open.
    brackets: usize,
    /// What is of the value once all that is ended.
    rest: Rest,
}

/// The lines that are of a value by where they stand.
#[derive(Clone, Copy)]
enum Rest {
    Nothing,
    /// Those before the first that is not indented further, as in a block of YAML.
    Block,
    /// The same for a name that has nothing beside it. The entries of a list may stand as far left as
    /// their name.
    Nested,
    /// Those before the first that is not indented further or has a setting of its own.
    Deeper,
    /// Those before the next section that is not indented further.
    Section,
    /// The text and the elements in an element of markup.
    Element,
    /// The text of an element that another element ends.
    Text,
    /// What follows a `key` that is an element, as in a property list: all up to the next one or to the end
    /// of the element around it.
    Keyed,
}

const READING: Reading = Reading {
    kind: Kind::Settings,
    braces: Braces::All,
    ends_at_comma: false,
};

/// The line up to the first name that speaks of a secret and with it, and what is open behind the line. In
/// a file of markup, as XML is, a value may be the text of an element.
pub(super) fn cut(line: &str, is_markup: bool) -> Option<(&str, Open)> {
    let (before, name, behind) = first_secret_name(line)?;
    let open = if is_secret_section(line) {
        Open::with(line, None, 0, Rest::Section)
    } else if let Some(rest) = is_markup.then(|| rest_of_element(before, behind)).flatten() {
        Open::with(line, None, 0, rest)
    } else {
        behind_name(line, before, name, behind)
    };
    Some((before, open))
}

/// What is open behind a line in which a value stands behind a sign.
pub(super) fn behind_sign(line: &str, before: &str, value: &str) -> Open {
    // The setting may stand inside a quoted text, as in `"user=sender password=..."`.
    match inside(before) {
        Inside::Comment => Open::with(line, None, 0, Rest::Nothing),
        Inside::Quote(quote) => match behind_quote(value, quote) {
            Some(rest) => Open::of_value(line, before, rest, quote.chars().next()),
            None => Open::with(line, Some(Until::Quote(quote)), 0, Rest::Deeper),
        },
        Inside::Nothing => Open::of_value(line, before, value, None),
    }
}

fn behind_name(line: &str, before: &str, name: &str, behind: &str) -> Open {
    let nothing = || Open::with(line, None, 0, Rest::Nothing);
    let (behind, last) = match inside(before) {
        Inside::Comment => return nothing(),
        Inside::Nothing => (behind, name.chars().next_back()),
        Inside::Quote(quote) => match behind_quote(behind, quote) {
            Some(rest) => (rest, quote.chars().next()),
            None => return Open::with(line, Some(Until::Quote(quote)), 0, Rest::Deeper),
        },
    };
    // The brackets behind the name of a function are its body.
    let above = before.strip_suffix(name).unwrap_or_default();
    if behind.trim_start().starts_with("()") || above.trim() == "function" {
        return nothing();
    }
    if let Some(value) = behind_its_sign(before, behind) {
        return Open::of_value(line, before, value, None);
    }
    let carried = READING.read(behind, last, 0);
    // A flag alone is followed by its value, as in a list of arguments with one on each line.
    let is_flag =
        name.starts_with("--") && carried.text.is_some() && !behind.contains(char::is_alphanumeric);
    let until = carried
        .until
        .or_else(|| is_flag.then_some(Until::Continued));
    Open::with(line, until, carried.brackets, Rest::Nothing)
}

/// The element that a text begins and whose sign it does not end; none for a type in angle brackets, which
/// stands right behind a name.
fn open_tag(text: &str) -> Option<&str> {
    let (outside, tag) = text.rsplit_once('<')?;
    let last = outside.chars().next_back();
    let stands_alone = last.is_none_or(|last| !last.is_alphanumeric());
    let is_open = tag.starts_with(char::is_alphabetic) && !tag.contains('>');
    (stands_alone && is_open).then_some(tag)
}

/// Which lines are of the value when that is the text of an element: the name is its own or stands in
/// quotes beside it. None when the name is not in the sign of an element that ends in this line.
fn rest_of_element(before: &str, behind: &str) -> Option<Rest> {
    let name = open_tag(before)?;
    let is_own = !name.contains(char::is_whitespace);
    if !is_own && !matches!(inside(before), Inside::Quote(_)) {
        return None;
    }
    let (tag, text) = behind.split_once('>')?;
    let is_key = name.eq_ignore_ascii_case("key") && speaks_of_a_secret(own_text(text));
    Some(if tag.ends_with('/') {
        Rest::Nothing
    } else if is_key {
        Rest::Keyed
    } else if text.contains("</") {
        Rest::Nothing
    } else if is_own {
        Rest::Element
    } else {
        Rest::Text
    })
}

/// What stands behind the sign that follows a name; none when no sign gives it a value.
fn behind_its_sign<'t>(name: &str, behind: &'t str) -> Option<&'t str> {
    if open_tag(name).is_some_and(|tag| !tag.contains(char::is_whitespace)) {
        let (inside, value) = behind.split_once('>')?;
        return (!inside.ends_with('/')).then_some(value);
    }
    let is_around = |letter: char| {
        letter.is_whitespace() || matches!(letter, '"' | '\'' | '`' | ']' | '?' | '+' | '|' | '.')
    };
    let rest = behind.trim_start_matches(is_around);
    if let Some(value) = rest.strip_prefix(':') {
        // `::` stands between two names.
        return (!value.starts_with(':')).then(|| value.strip_prefix('=').unwrap_or(value));
    }
    let value = rest.strip_prefix('=')?;
    let compares = value.starts_with(['=', '~']);
    (!compares).then(|| value.strip_prefix('>').unwrap_or(value))
}

/// Which lines are of a value by where they stand, by the part of it on the line of its name.
fn rest_of(value: &str) -> Rest {
    // Behind the type and the name that YAML lets a value have, and without the comment behind it.
    let mut words = value
        .split_whitespace()
        .skip_while(|word| word.starts_with(['!', '&']))
        .take_while(|word| !word.starts_with('#'))
        .peekable();
    if words.peek().is_some_and(|word| is_block(word)) {
        return Rest::Block;
    }
    if words.any(|word| word.contains(char::is_alphanumeric)) {
        Rest::Deeper
    } else {
        Rest::Nested
    }
}

/// Whether a word says that a block of YAML follows, as `|` and `>-` do.
fn is_block(word: &str) -> bool {
    word.strip_prefix(['|', '>'])
        .is_some_and(|how| how.chars().all(|one| matches!(one, '+' | '-' | '0'..='9')))
}

impl Open {
    fn with(line: &str, until: Option<Until>, brackets: usize, rest: Rest) -> Self {
        Self {
            depth: first_name(line).0,
            until,
            brackets,
            rest,
        }
    }

    /// What is open behind a value.
    fn of_value(line: &str, before: &str, value: &str, last: Option<char>) -> Self {
        let Carried {
            until,
            brackets,
            text,
            ..
        } = READING.read(value, last, 0);
        // A bracket that was opened before the name ends the value where it is closed.
        let count = |signs: [char; 3]| before.matches(signs).count();
        let is_over = text.is_none() && count(['(', '[', '{']) > count([')', ']', '}']);
        let rest = if until.is_some() || brackets > 0 {
            Rest::Deeper
        } else if is_over {
            Rest::Nothing
        } else {
            rest_of(value)
        };
        Self::with(line, until, brackets, rest)
    }

    /// What is open behind a private key that ends as this says.
    pub(super) fn of_key(line: &str, until: Option<Until>) -> Self {
        Self::with(line, until, 0, Rest::Nothing)
    }

    /// Takes the next line; none when it is not of the value.
    pub(super) fn take(self, line: &str) -> Option<Self> {
        let is_open = self.until.is_some() || self.brackets > 0;
        if !is_open && !self.has_by_place(line) {
            return None;
        }
        let is_read = match self.rest {
            // In a block of YAML and in the text of markup no quote and no bracket means anything.
            Rest::Nothing | Rest::Block | Rest::Element | Rest::Text | Rest::Keyed => false,
            Rest::Nested | Rest::Deeper | Rest::Section => !is_beside(line),
        };
        if !is_open && !is_read {
            return Some(self);
        }
        let Carried {
            until, brackets, ..
        } = READING.go_on(line, self.until, self.brackets);
        Some(Self {
            until,
            brackets,
            ..self
        })
    }

    fn has_by_place(&self, line: &str) -> bool {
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
            Rest::Section => is_beside(line) || is_deeper || section(line).is_none(),
            Rest::Element => is_deeper || !line.trim_start().starts_with('<'),
            Rest::Text => !line.trim_start().starts_with('<'),
            Rest::Keyed => {
                let begins = line.trim_start();
                is_deeper || !(begins.starts_with("<key") || begins.starts_with("</"))
            }
        }
    }
}
