//! Lines of a text by what they say, wherever they stand now.

use yw_code_model::digest::Digest;

use crate::address::Lines;

/// Where lines stand that were looked at before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passage {
    Here(Lines),
    /// More than once.
    Several,
    Nowhere,
}

/// The digest of these lines; none when the text does not have them. The sign that ends the last of them is
/// no part of it, so that it is the same at the end of a file.
pub fn passage_of(text: &str, lines: Lines) -> Option<Digest> {
    let all: Vec<&str> = text.split_inclusive('\n').collect();
    let first = usize::try_from(lines.first.checked_sub(1)?).ok()?;
    let last = usize::try_from(lines.last).ok()?;
    all.get(first..last)
        .filter(|passage| !passage.is_empty())
        .map(digest_of)
}

/// Where the lines are whose digest this is. They stood at `lines`.
pub fn where_is(text: &str, lines: Lines, digest: Digest) -> Passage {
    if passage_of(text, lines) == Some(digest) {
        return Passage::Here(lines);
    }
    let all: Vec<&str> = text.split_inclusive('\n').collect();
    let count = lines.last.saturating_sub(lines.first).saturating_add(1);
    let Ok(length) = usize::try_from(count) else {
        return Passage::Nowhere;
    };
    let mut found = Passage::Nowhere;
    for (first, passage) in (1..).zip(all.windows(length)) {
        if digest_of(passage) != digest {
            continue;
        }
        if found != Passage::Nowhere {
            return Passage::Several;
        }
        found = Passage::Here(Lines {
            first,
            last: first.saturating_add(count).saturating_sub(1),
        });
    }
    found
}

fn digest_of(passage: &[&str]) -> Digest {
    let text = passage.concat();
    Digest::of(text.strip_suffix('\n').unwrap_or(&text).as_bytes())
}
