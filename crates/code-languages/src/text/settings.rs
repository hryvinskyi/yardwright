//! The settings in a line of a text whose language nobody knows.

/// A setting whose name speaks of a secret.
pub(super) struct Setting<'l> {
    /// The line up to the sign, the name with it.
    pub(super) before: &'l str,
    /// All that stands behind the sign.
    pub(super) value: &'l str,
}

/// A sign that sets a value, with what stands on both sides.
struct Sign<'l> {
    before: &'l str,
    /// The name, of which some letters may stand in quotes or brackets.
    name: &'l str,
    value: &'l str,
    /// Whether it is a sign of a setting wherever it stands. Of `:` without a blank behind it that is not
    /// known: it stands in addresses too.
    is_sure: bool,
}

/// What a name holds that speaks of a secret, in small letters.
const OF_SECRETS: [&str; 6] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "credential",
];

/// The ends of a word that speaks of one. They stand inside of other words too, as in `keyboard`.
const ENDS_OF_SECRETS: [&str; 4] = ["key", "keys", "pass", "pwd"];

/// How many letters of the name of an entry are looked at.
const MOST_OF_A_NAME: usize = 200;

/// The first setting of a line whose name speaks of a secret.
pub(super) fn secret_setting(line: &str) -> Option<Setting<'_>> {
    signs(line)
        .find(|sign| speaks_of_a_secret(sign.name))
        .map(|sign| Setting {
            before: sign.before,
            value: sign.value,
        })
}

/// Whether a line sets a value for any name.
pub(super) fn sets_something(line: &str) -> bool {
    signs(line).any(|sign| sign.is_sure && !sign.name.is_empty())
}

/// The settings that hold the name of an entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EntryName {
    Name,
    Key,
}

/// The names of entries that a line sets, and of each whether it speaks of a secret.
pub(super) fn entry_names(line: &str) -> impl Iterator<Item = (EntryName, bool)> {
    signs(line).filter_map(|sign| {
        let name = if sign.name.eq_ignore_ascii_case("name") {
            EntryName::Name
        } else if sign.name.eq_ignore_ascii_case("key") {
            EntryName::Key
        } else {
            return None;
        };
        Some((name, speaks_of_a_secret(own_text(sign.value))))
    })
}

/// The first setting of a line that is called `value`.
pub(super) fn value_setting(line: &str) -> Option<Setting<'_>> {
    signs(line)
        .find(|sign| sign.name.eq_ignore_ascii_case("value"))
        .map(|sign| Setting {
            before: sign.before,
            value: sign.value,
        })
}

/// What stands behind a sign without the quotes around it and without what follows it.
fn own_text(value: &str) -> &str {
    let value = value.trim_start();
    // No more of a long line is read again for each of its names.
    let end = value.char_indices().nth(MOST_OF_A_NAME);
    let value = end
        .and_then(|(end, _)| value.split_at_checked(end))
        .map_or(value, |(value, _)| value);
    for quote in ['"', '\'', '`'] {
        if let Some(quoted) = value.strip_prefix(quote) {
            return quoted.split(quote).next().unwrap_or(quoted);
        }
    }
    let ends = |letter: char| matches!(letter, ',' | ';' | '}' | ']' | '<' | '#');
    value.split(ends).next().unwrap_or(value)
}

/// The name of the section that a line begins, as in `[mail]`, `[[mail]]` and `[mail "sender"]`; none for
/// a list and for the brackets of a call.
pub(super) fn section(line: &str) -> Option<&str> {
    let (name, behind) = line.trim().strip_prefix('[')?.split_once(']')?;
    let name = name.trim_start_matches('[').trim();
    let behind = behind.trim_start_matches(']').trim_start();
    let is_alone = behind.is_empty() || behind.starts_with(['#', ';']);
    (is_alone && !name.is_empty() && !name.contains([',', '('])).then_some(name)
}

/// Whether a line begins a section whose name speaks of a secret.
pub(super) fn is_secret_section(line: &str) -> bool {
    section(line).is_some_and(speaks_of_a_secret)
}

/// Whether a line may stand right below the name of a section. Some languages put a word in brackets
/// above a declaration, and that has several words and no `=`.
pub(super) fn is_in_a_section(line: &str) -> bool {
    let name = line.split_once(':').map_or(line, |(name, _)| name);
    line.contains('=') || !name.trim().contains(char::is_whitespace)
}

fn signs(line: &str) -> impl Iterator<Item = Sign<'_>> {
    line.match_indices([':', '=', '>'])
        .filter_map(move |(at, sign)| {
            let (before, rest) = line.split_at_checked(at)?;
            let behind = rest.strip_prefix(sign)?;
            let last = before.chars().next_back();
            let next = behind.chars().next();
            match sign {
                ":" => {
                    // `::` stands between two names.
                    let sets = last != Some(':') && next != Some(':');
                    let is_apart = next.is_none_or(|next| next.is_whitespace() || next == '=');
                    sets.then(|| Sign {
                        before,
                        name: name_before(before),
                        value: behind.strip_prefix('=').unwrap_or(behind),
                        is_sure: is_apart || matches!(last, Some('"' | '\'')),
                    })
                }
                "=" => {
                    let compares = matches!(last, Some('=' | '!' | '<' | '>' | '~'))
                        || matches!(next, Some('=' | '~'));
                    // The sign of `:=` was looked at with the colon.
                    (!compares && last != Some(':')).then(|| Sign {
                        before,
                        name: name_before(before),
                        value: behind.strip_prefix('>').unwrap_or(behind),
                        // A key in letters and digits may end with this sign.
                        is_sure: !behind.trim().is_empty(),
                    })
                }
                _ => Some(Sign {
                    before,
                    name: tag_before(before)?,
                    value: behind,
                    is_sure: true,
                }),
            }
        })
}

/// The name that ends a text. Quotes and brackets around it and the first part of a sign, as of `+=` and
/// of `?:`, are passed over.
fn name_before(text: &str) -> &str {
    let is_around = |letter: char| {
        letter.is_whitespace() || matches!(letter, '"' | '\'' | '`' | ']' | '?' | '+' | '|' | '.')
    };
    let text = text.trim_end_matches(is_around);
    let is_part = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '-' | '.');
    let above = text.trim_end_matches(is_part).len();
    text.split_at_checked(above).map_or("", |(_, name)| name)
}

/// The name of the element that a text begins, when it ends inside the sign of the beginning; none for a
/// type in angle brackets, which stands right behind a name.
fn tag_before(text: &str) -> Option<&str> {
    // No further back than to the sign before, so that a long line is not read again for each of its signs.
    let (outside, tag) = text.split_at_checked(text.rfind(['<', '>'])?)?;
    let tag = tag.strip_prefix('<')?;
    let stands_alone = outside
        .chars()
        .next_back()
        .is_none_or(|letter| letter.is_whitespace() || letter == '>');
    let is_whole = tag.ends_with('/');
    let name = tag
        .split(|letter: char| letter.is_whitespace() || letter == '/')
        .next()?;
    let begins = name.starts_with(|first: char| first.is_alphabetic() || first == '_');
    (stands_alone && !is_whole && begins).then_some(name)
}

/// Whether a name speaks of a password, of a token, of a key or of another secret.
fn speaks_of_a_secret(name: &str) -> bool {
    let small = name.to_lowercase();
    OF_SECRETS.iter().any(|word| small.contains(word))
        || words(name).iter().any(|word| {
            let mut ends = ENDS_OF_SECRETS.iter();
            ends.any(|end| word.ends_with(end))
        })
}

/// The words of a name in small letters: `smtpPass`, `smtp_pass` and `smtp-pass` have the same two.
fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut was_small = false;
    for letter in name.chars() {
        if !letter.is_alphanumeric() || (was_small && letter.is_uppercase()) {
            words.push(String::new());
        }
        if letter.is_alphanumeric()
            && let Some(word) = words.last_mut()
        {
            word.extend(letter.to_lowercase());
        }
        was_small = letter.is_lowercase();
    }
    words
}
