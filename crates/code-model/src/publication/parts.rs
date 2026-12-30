//! Texts that are cut into parts, since one of them may be larger than a pack.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::digest::Digest;

/// The longest text of one part, in bytes. A pack holds it even when JSON writes each byte of it with
/// six.
pub const MOST_PART_BYTES: usize = 512 * 1024;

/// The most parts of one text. The longest facts that are kept have fewer.
pub const MOST_PARTS: u32 = 160;

/// A part of the canonical text of one file's facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactsPart {
    /// The digest of the whole text.
    pub facts: Digest,
    /// Which part it is, from zero.
    pub part: u32,
    /// How many parts there are.
    pub parts: u32,
    /// The text of the part.
    pub text: String,
}

/// A part of the text of one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextPart {
    /// The digest of the whole text.
    pub content: Digest,
    /// Which part it is, from zero.
    pub part: u32,
    /// How many parts there are.
    pub parts: u32,
    /// The text of the part.
    pub text: String,
}

/// Why parts do not make one text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum JoinRefused {
    /// There is no part.
    #[error("there is no part")]
    Nothing,
    /// The parts name different texts, or different numbers of parts.
    #[error("the parts are not of one text")]
    Mixed,
    /// A part is not there.
    #[error("part {part} is missing")]
    Missing {
        /// The part, from zero.
        part: u32,
    },
    /// A part is there twice, or stands behind the last one.
    #[error("part {part} is one too many")]
    Repeated {
        /// The part, from zero.
        part: u32,
    },
    /// The text is not the one that the parts name.
    #[error("the parts give another text than they name")]
    Changed,
}

impl FactsPart {
    pub(crate) fn cut(facts: Digest, text: &str) -> Vec<Self> {
        cut(text)
            .map(|(part, parts, text)| Self {
                facts,
                part,
                parts,
                text: text.to_owned(),
            })
            .collect()
    }

    pub(crate) fn join(parts: &[Self]) -> Result<(Digest, String), JoinRefused> {
        join(parts.iter().map(|part| Part {
            whole: part.facts,
            part: part.part,
            parts: part.parts,
            text: &part.text,
        }))
    }
}

impl TextPart {
    /// The text of a file in parts that are small enough to be sent.
    pub fn cut(text: &str) -> Vec<Self> {
        let content = Digest::of(text.as_bytes());
        cut(text)
            .map(|(part, parts, text)| Self {
                content,
                part,
                parts,
                text: text.to_owned(),
            })
            .collect()
    }

    /// Puts the parts of one text together, in whatever order they came, and gives its digest too.
    ///
    /// # Errors
    /// [`JoinRefused`] when they are not all the parts of one text with the digest they name.
    pub fn join(parts: &[Self]) -> Result<(Digest, String), JoinRefused> {
        join(parts.iter().map(|part| Part {
            whole: part.content,
            part: part.part,
            parts: part.parts,
            text: &part.text,
        }))
    }
}

struct Part<'a> {
    whole: Digest,
    part: u32,
    parts: u32,
    text: &'a str,
}

/// Cuts between two characters. An empty text has one part.
fn cut(text: &str) -> impl Iterator<Item = (u32, u32, &str)> {
    let mut cut = Vec::new();
    let mut rest = text;
    while rest.len() > MOST_PART_BYTES {
        let (part, behind) = rest.split_at(rest.floor_char_boundary(MOST_PART_BYTES));
        cut.push(part);
        rest = behind;
    }
    cut.push(rest);
    let parts = u32::try_from(cut.len()).unwrap_or(u32::MAX);
    (0..parts)
        .zip(cut)
        .map(move |(part, text)| (part, parts, text))
}

fn join<'a>(parts: impl Iterator<Item = Part<'a>>) -> Result<(Digest, String), JoinRefused> {
    let mut sorted: Vec<Part<'a>> = parts.collect();
    sorted.sort_by_key(|part| part.part);
    let (whole, count) = sorted
        .first()
        .map(|first| (first.whole, first.parts))
        .ok_or(JoinRefused::Nothing)?;
    let mut text = String::new();
    let mut next = 0;
    for part in &sorted {
        if part.whole != whole || part.parts != count {
            return Err(JoinRefused::Mixed);
        }
        if part.part > next && next < count {
            return Err(JoinRefused::Missing { part: next });
        }
        if part.part != next || next >= count {
            return Err(JoinRefused::Repeated { part: part.part });
        }
        text.push_str(part.text);
        next += 1;
    }
    if next < count {
        return Err(JoinRefused::Missing { part: next });
    }
    if Digest::of(text.as_bytes()) != whole {
        return Err(JoinRefused::Changed);
    }
    Ok((whole, text))
}
