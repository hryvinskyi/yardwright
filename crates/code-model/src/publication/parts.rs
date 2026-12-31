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
    /// What stands in the part.
    #[serde(flatten)]
    pub text: PartText,
}

/// What stands in a part of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartText {
    /// Letters, as in every file that is UTF-8.
    Text(String),
    /// Bytes of a file in another encoding. JSON has them in Base64.
    #[serde(with = "base64_text")]
    Bytes(Vec<u8>),
}

impl PartText {
    /// The bytes of the file.
    pub const fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Bytes(bytes) => bytes.as_slice(),
        }
    }
}

mod base64_text {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&URL_SAFE_NO_PAD.encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(from)?;
        URL_SAFE_NO_PAD.decode(text).map_err(D::Error::custom)
    }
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
        numbered(cut(text))
            .map(|(part, parts, text)| Self {
                facts,
                part,
                parts,
                text: text.to_owned(),
            })
            .collect()
    }

    pub(crate) fn join(parts: &[Self]) -> Result<(Digest, String), JoinRefused> {
        let (whole, sorted) = sort(parts, |part| (part.facts, part.part, part.parts))?;
        let text: String = sorted.iter().map(|part| part.text.as_str()).collect();
        is_whole(whole, text.as_bytes())?;
        Ok((whole, text))
    }
}

impl TextPart {
    /// The text of a file in parts that are small enough to be sent.
    pub fn cut(text: &[u8]) -> Vec<Self> {
        let content = Digest::of(text);
        let texts: Vec<PartText> = match str::from_utf8(text) {
            Ok(text) => cut(text)
                .into_iter()
                .map(|text| PartText::Text(text.to_owned()))
                .collect(),
            Err(_) => text
                .chunks(MOST_PART_BYTES)
                .map(|bytes| PartText::Bytes(bytes.to_vec()))
                .collect(),
        };
        numbered(texts)
            .map(|(part, parts, text)| Self {
                content,
                part,
                parts,
                text,
            })
            .collect()
    }

    /// Puts the parts of one text together, in whatever order they came, and gives its digest too.
    ///
    /// # Errors
    /// [`JoinRefused`] when they are not all the parts of one text with the digest they name.
    pub fn join(parts: &[Self]) -> Result<(Digest, Vec<u8>), JoinRefused> {
        let (whole, sorted) = sort(parts, |part| (part.content, part.part, part.parts))?;
        let text = sorted
            .iter()
            .flat_map(|part| part.text.as_bytes())
            .copied()
            .collect::<Vec<u8>>();
        is_whole(whole, &text)?;
        Ok((whole, text))
    }
}

/// Cuts between two characters. An empty text has one part.
fn cut(text: &str) -> Vec<&str> {
    let mut cut = Vec::new();
    let mut rest = text;
    while rest.len() > MOST_PART_BYTES {
        let (part, behind) = rest.split_at(rest.floor_char_boundary(MOST_PART_BYTES));
        cut.push(part);
        rest = behind;
    }
    cut.push(rest);
    cut
}

/// Each part with its number and the number of all.
fn numbered<T>(cut: Vec<T>) -> impl Iterator<Item = (u32, u32, T)> {
    let parts = u32::try_from(cut.len()).unwrap_or(u32::MAX);
    (0..parts)
        .zip(cut)
        .map(move |(number, part)| (number, parts, part))
}

/// The parts in their order, with the digest that they name, when all of them are there. `of` gives the
/// digest that a part names, its number and the number of all.
fn sort<T>(
    parts: &[T],
    of: impl Fn(&T) -> (Digest, u32, u32),
) -> Result<(Digest, Vec<&T>), JoinRefused> {
    let mut sorted: Vec<&T> = parts.iter().collect();
    sorted.sort_by_key(|part| of(part).1);
    let (whole, _, count) = sorted
        .first()
        .map(|first| of(first))
        .ok_or(JoinRefused::Nothing)?;
    let mut next = 0;
    for part in &sorted {
        let (digest, number, parts) = of(part);
        if (digest, parts) != (whole, count) {
            return Err(JoinRefused::Mixed);
        }
        if number > next && next < count {
            return Err(JoinRefused::Missing { part: next });
        }
        if number != next || next >= count {
            return Err(JoinRefused::Repeated { part: number });
        }
        next += 1;
    }
    if next < count {
        return Err(JoinRefused::Missing { part: next });
    }
    Ok((whole, sorted))
}

fn is_whole(named: Digest, text: &[u8]) -> Result<(), JoinRefused> {
    if Digest::of(text) == named {
        Ok(())
    } else {
        Err(JoinRefused::Changed)
    }
}
