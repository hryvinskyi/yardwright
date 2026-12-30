//! Where the packs of one kind are gone on with.

use std::fmt;

use super::{Pack, PackKind, PackRows};
use crate::digest::Digest;

/// What came before the next pack of a kind. Its text is what a sender is asked with; whoever takes
/// the packs works it out from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PackCursor {
    /// Packs that have an order.
    List {
        /// The place of the next pack.
        place: u32,
        /// How many rows came before it.
        rows: u64,
    },
    /// Parts of texts that are asked for by digest, in the order of the digests.
    Asked {
        /// The text of the last part.
        digest: Digest,
        /// The number of the last part.
        part: u32,
    },
}

impl PackCursor {
    /// What came before the pack that follows this one; none when no pack can follow, because this one
    /// is empty.
    pub fn behind(before: Option<&Self>, pack: &Pack) -> Option<Self> {
        let asked =
            |last: Option<(Digest, u32)>| last.map(|(digest, part)| Self::Asked { digest, part });
        match &pack.rows {
            PackRows::Facts(parts) => asked(parts.last().map(|part| (part.facts, part.part))),
            PackRows::Texts(parts) => asked(parts.last().map(|part| (part.content, part.part))),
            PackRows::Files(_)
            | PackRows::Packages(_)
            | PackRows::Interfaces(_)
            | PackRows::Witnesses(_)
            | PackRows::Bindings(_)
            | PackRows::Observations(_)
            | PackRows::Gaps(_) => {
                let before = match before {
                    Some(Self::List { rows, .. }) => *rows,
                    Some(Self::Asked { .. }) | None => 0,
                };
                let rows = u64::try_from(pack.rows.len()).unwrap_or(u64::MAX);
                (rows > 0).then(|| Self::List {
                    place: pack.place.saturating_add(1),
                    rows: before.saturating_add(rows),
                })
            }
        }
    }

    /// Reads the text of a cursor of a kind; none when it is not one.
    pub fn read(kind: PackKind, text: &str) -> Option<Self> {
        let (first, second) = text.split_once('.')?;
        let cursor = if kind.is_asked_for() {
            Self::Asked {
                digest: first.parse().ok()?,
                part: second.parse().ok()?,
            }
        } else {
            Self::List {
                place: first.parse().ok()?,
                rows: second.parse().ok()?,
            }
        };
        (cursor.to_string() == text).then_some(cursor)
    }
}

impl fmt::Display for PackCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::List { place, rows } => write!(f, "{place}.{rows}"),
            Self::Asked { digest, part } => write!(f, "{digest}.{part}"),
        }
    }
}
