//! Where somebody is in the text, as their program says it.

use serde::de::IgnoredAny;

use crate::text::Writer;
use crate::wire::{Malformed, Reader, Writing};

/// The longest that somebody may say of where they are, in bytes.
pub const MOST_PRESENCE: usize = 4 * 1024;

/// What a program sends of somebody who is gone.
const GONE: &str = "null";

/// What the program of one writer said last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Presence {
    clock: u32,
    /// JSON, which the programs of the others read.
    said: String,
}

impl Presence {
    /// Reads what the program of `writer` says, and of nobody else.
    pub(crate) fn read(bytes: &[u8], writer: Writer) -> Result<Self, Malformed> {
        let mut reader = Reader::new(bytes);
        if reader.number()? != 1 || reader.number()? != writer.number() {
            return Err(Malformed);
        }
        let clock = reader.short()?;
        let said = reader.text()?;
        if reader.left() > 0 || said.len() > MOST_PRESENCE || clock == u32::MAX {
            return Err(Malformed);
        }
        serde_json::from_str::<IgnoredAny>(said).map_err(|_| Malformed)?;
        let said = said.to_owned();
        Ok(Self { clock, said })
    }

    /// Whether it was said after `other`.
    pub(crate) const fn is_after(&self, other: &Self) -> bool {
        self.clock > other.clock
    }

    /// The same program, gone: it counts as said later.
    pub(crate) fn gone(&self) -> Self {
        Self {
            clock: self.clock.saturating_add(1),
            said: GONE.to_owned(),
        }
    }

    pub(crate) fn is_gone(&self) -> bool {
        self.said == GONE
    }
}

/// The bytes that say where all of these are.
pub(crate) fn told<'p>(people: impl ExactSizeIterator<Item = (Writer, &'p Presence)>) -> Vec<u8> {
    let count = u64::try_from(people.len()).unwrap_or(u64::MAX);
    let begun = Writing::default().number(count);
    people
        .fold(begun, |told, (writer, presence)| {
            told.number(writer.number())
                .number(u64::from(presence.clock))
                .piece(presence.said.as_bytes())
        })
        .bytes()
}
