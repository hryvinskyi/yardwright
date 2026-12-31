//! What a text names outside its links: code, commits, numbers of a tracker, tags.

use crate::place::Span;

/// Something that a text names. Whether it is there, others know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub span: Span,
    pub said: Said,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// Code, by everything that the words can mean.
    Code(Vec<CodeAddress>),
    Commit(String),
    /// `#42` or `owner/name#42`.
    Item {
        repository: Option<String>,
        number: u64,
    },
    /// Without its `#`.
    Tag(String),
}

/// Where code can be, by the form of the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeAddress {
    File {
        path: String,
        lines: Option<Lines>,
    },
    /// A symbol of a file.
    InFile {
        path: String,
        symbol: Vec<String>,
    },
    /// Names from the outer one to that which is meant.
    Symbol(Vec<String>),
    /// One word that looks like a name of code.
    Name(String),
}

/// Lines of a file, the first being 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lines {
    pub first: u32,
    pub last: u32,
}

/// What the `words` in backticks, which stand at `span` with them, can name.
pub(crate) fn code_said(text: &str, span: Span, words: &str) -> Option<Mention> {
    let words = words.trim();
    let said = if is_commit(words) {
        Said::Commit(words.to_owned())
    } else {
        let addresses = addresses_of(words);
        if addresses.is_empty() {
            return None;
        }
        Said::Code(addresses)
    };
    let signs = |sign: char| sign == '`' || sign.is_whitespace();
    let raw = span.of(text);
    let start = span.start + raw.len() - raw.trim_start_matches(signs).len();
    let end = span.start + raw.trim_end_matches(signs).len();
    Some(Mention {
        span: Span::new(start, end),
        said,
    })
}

/// Whether `word` can be the hash of a commit. One without a digit is a word such as `defaced`.
fn is_commit(word: &str) -> bool {
    (7..=40).contains(&word.len())
        && word
            .bytes()
            .all(|sign| matches!(sign, b'0'..=b'9' | b'a'..=b'f'))
        && word.contains(|sign: char| sign.is_ascii_digit())
}

fn addresses_of(words: &str) -> Vec<CodeAddress> {
    if words.contains(char::is_whitespace) || words.contains("://") {
        return Vec::new();
    }
    let mut addresses = Vec::new();
    if let Some((path, symbol)) = words.split_once("::")
        && is_path(path)
        && let Some(symbol) = names_of(symbol)
    {
        addresses.push(CodeAddress::InFile {
            path: path.to_owned(),
            symbol,
        });
    }
    addresses.extend(file_of(words));
    match names_of(words) {
        Some(names) if names.len() > 1 => addresses.push(CodeAddress::Symbol(names)),
        Some(names) => addresses.extend(
            names
                .into_iter()
                .filter(|name| words.ends_with("()") || is_like_code(name))
                .map(CodeAddress::Name),
        ),
        None => {}
    }
    addresses
}

fn file_of(words: &str) -> Option<CodeAddress> {
    if is_path(words) {
        let path = words.to_owned();
        return Some(CodeAddress::File { path, lines: None });
    }
    let (path, lines) = words.rsplit_once(':')?;
    let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
    let number = |word: &str| {
        let is_number = word.bytes().all(|sign| sign.is_ascii_digit());
        is_number.then(|| word.parse().ok()).flatten()
    };
    let lines = Lines {
        first: number(first)?,
        last: number(last)?,
    };
    (is_path(path) && 0 < lines.first && lines.first <= lines.last).then(|| CodeAddress::File {
        path: path.to_owned(),
        lines: Some(lines),
    })
}

/// Whether `word` has the form of a path in a repository: a `/` in it, or the ending of a file.
fn is_path(word: &str) -> bool {
    let is_whole = word
        .chars()
        .all(|sign| sign.is_alphanumeric() || "/._-@+$()[]~".contains(sign));
    if !is_whole || word.starts_with(['/', '-', '~']) || word.ends_with("()") {
        return false;
    }
    if word.contains('/') {
        let is_package = word.starts_with('@') && word.matches('/').count() == 1;
        return !is_package && !word.contains("//") && word.contains(char::is_alphanumeric);
    }
    let Some((stem, ending)) = word.rsplit_once('.') else {
        return false;
    };
    ending.starts_with(|sign: char| sign.is_ascii_alphabetic())
        && ending.chars().all(|sign| sign.is_ascii_alphanumeric())
        && !is_version(word)
        && !stem.ends_with('.')
}

/// Whether `word` counts versions, as in `1.2.x` or `1.2.rc1`.
fn is_version(word: &str) -> bool {
    let word = word.strip_prefix('v').unwrap_or(word);
    let is_number = |part: &str| {
        let is_digit = |sign: u8| sign.is_ascii_digit();
        part == "x" || (!part.is_empty() && part.bytes().all(is_digit))
    };
    let parts = word.split('.').count();
    let numbers = word.split('.').take_while(|part| is_number(part)).count();
    numbers == parts || (numbers > 1 && numbers + 1 == parts)
}

/// The names that `words` consist of, parted by `::`, `\`, `->`, `#` or a dot, without the `()` behind them.
fn names_of(words: &str) -> Option<Vec<String>> {
    let words = words.strip_suffix("()").unwrap_or(words);
    let words = words.strip_prefix('\\').unwrap_or(words);
    let mut names = Vec::new();
    let mut rest = words;
    loop {
        let end = rest.find(|sign| !is_of_name(sign)).unwrap_or(rest.len());
        let (name, behind) = rest.split_at_checked(end)?;
        let starts_well = name.starts_with(|sign: char| !sign.is_numeric());
        if !starts_well || !name.contains(char::is_alphabetic) {
            return None;
        }
        names.push(name.to_owned());
        if behind.is_empty() {
            return Some(names);
        }
        rest = ["::", "->", "\\", "#", "."]
            .iter()
            .find_map(|sign| behind.strip_prefix(sign))?;
    }
}

fn is_of_name(sign: char) -> bool {
    sign.is_alphanumeric() || sign == '_' || sign == '$'
}

/// Whether a single word is written as names of code are, and words of a language are not.
fn is_like_code(name: &str) -> bool {
    let signs: Vec<char> = name.chars().collect();
    let has_two_capitals = signs.iter().filter(|sign| sign.is_uppercase()).count() > 1;
    let rises = signs
        .windows(2)
        .any(|pair| matches!(pair, [low, high] if low.is_lowercase() && high.is_uppercase()));
    let is_joined = signs.windows(3).any(|three| {
        matches!(three, [before, '_', behind] if before.is_alphanumeric() && behind.is_alphanumeric())
    });
    has_two_capitals || rises || is_joined
}

/// Adds the numbers and tags in the piece `run` of a text, which holds no sign of Markdown.
pub(crate) fn mentions_of(text: &str, run: Span, mentions: &mut Vec<Mention>) {
    let words = run.of(text);
    // Where the last number ends.
    let mut counted = None;
    for (at, _) in words.match_indices('#') {
        let hash = run.start + at;
        let before = words.get(..at).unwrap_or_default();
        let behind = words.get(at + 1..).unwrap_or_default();
        let is_of_word = |sign: char| sign.is_alphanumeric() || matches!(sign, '_' | '-' | '/');
        let end = behind
            .find(|sign| !is_of_word(sign))
            .unwrap_or(behind.len());
        let word = behind.get(..end).unwrap_or_default();
        let digits = word.trim_end_matches(['/', '-']);
        let is_number = !digits.is_empty() && digits.bytes().all(|sign| sign.is_ascii_digit());
        let number = is_number
            .then(|| digits.parse().ok())
            .flatten()
            .filter(|&number| number > 0);
        let repository = repository_at_end(before);
        let start = hash - repository.map_or(0, str::len);
        let is_apart = text
            .get(..start)
            .and_then(|before| before.chars().next_back())
            .is_none_or(|sign| sign.is_whitespace() || "([{\"'«„“”‘’*_~|>,;:–—".contains(sign));
        // The next one of a row, as in `#42/#43`.
        let is_next =
            before.ends_with(['/', '-']) && counted.is_some_and(|end: usize| end + 1 == start);
        if !is_apart && !is_next {
            continue;
        }
        if is_number {
            counted = Some(hash + 1 + digits.len());
        }
        let said = match (number, repository) {
            (Some(number), repository) => Said::Item {
                repository: repository.map(str::to_owned),
                number,
            },
            (None, None) if !digits.is_empty() && !is_number => {
                Said::Tag(word.trim_end_matches('/').to_owned())
            }
            (None, _) => continue,
        };
        let length = match &said {
            Said::Tag(tag) => tag.len(),
            Said::Item { .. } | Said::Code(_) | Said::Commit(_) => digits.len(),
        };
        mentions.push(Mention {
            span: Span::new(start, hash + 1 + length),
            said,
        });
    }
}

/// The `owner/name` that `words` end with.
fn repository_at_end(words: &str) -> Option<&str> {
    let is_of_owner = |sign: char| sign.is_ascii_alphanumeric() || sign == '-';
    let ahead = words.trim_end_matches(|sign| is_of_owner(sign) || matches!(sign, '.' | '_'));
    let owner = ahead.strip_suffix('/')?;
    let start = owner.trim_end_matches(is_of_owner).len();
    let is_whole = ahead.len() < words.len() && start < owner.len();
    is_whole.then(|| words.get(start..)).flatten()
}

#[cfg(test)]
#[path = "mention_tests.rs"]
mod tests;
