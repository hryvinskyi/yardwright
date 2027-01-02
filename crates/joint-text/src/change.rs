//! A change that somebody sent, read before the library that puts it into the text.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::text::{Known, NAME, Writer};
use crate::wire::{Malformed, Reader};

/// What the first byte of a block says of the rest.
mod block {
    pub(super) const KIND: u8 = 0b0001_1111;
    pub(super) const UNDER_A_KEY: u8 = 0b0010_0000;
    pub(super) const RIGHT: u8 = 0b0100_0000;
    pub(super) const LEFT: u8 = 0b1000_0000;

    pub(super) const DELETED: u8 = 1;
    pub(super) const STRING: u8 = 4;
    pub(super) const SKIPPED: u8 = 10;
}

/// The last place that a writer may reach in what they wrote.
const MOST_WRITTEN: u32 = u32::MAX >> 1;

/// Why a change is not put into the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChangeRefused {
    /// The bytes are no change that Yjs writes.
    #[error("the bytes are no change of a text")]
    Malformed,
    /// It puts something else than plain text into the document, or a carriage return.
    #[error("the change has something other than plain text whose lines end with a line feed")]
    NotText,
    /// It stands on another change that the text does not have.
    #[error("the change stands on another one that is missing here")]
    Gap,
}

impl From<Malformed> for ChangeRefused {
    fn from(Malformed: Malformed) -> Self {
        Self::Malformed
    }
}

/// A change of a text that has all the others it stands on.
#[derive(Debug, Clone, PartialEq)]
pub struct TextChange {
    bytes: Vec<u8>,
    inserted: usize,
    writers: BTreeSet<Writer>,
    extent: Extent,
}

impl TextChange {
    /// Reads a change for a text of which this much is `known`.
    ///
    /// # Errors
    /// [`ChangeRefused`] when it is not to be put into that text.
    pub fn read(bytes: Vec<u8>, known: &Known) -> Result<Self, ChangeRefused> {
        let mut reader = Reader::new(&bytes);
        let written = Written::read(&mut reader, known)?;
        let removed = removed(&mut reader)?;
        if reader.left() > 0 {
            return Err(ChangeRefused::Malformed);
        }
        let inserted = written.inserted;
        let brings = written.by.iter().filter(|(_, blocks)| !blocks.is_empty());
        let writers = brings.map(|(writer, _)| Writer::of(*writer)).collect();
        let reached = written.followed(known)?;
        let is_there = |piece: &Piece| {
            let after = reached.get(&piece.writer).copied().unwrap_or_default();
            piece.ends <= after.max(known.of(piece.writer))
        };
        if !removed.iter().all(is_there) {
            return Err(ChangeRefused::Gap);
        }
        Ok(Self {
            bytes,
            inserted,
            writers,
            extent: Extent {
                reached: Known::reaching(reached),
                removed: Removed::of(removed),
            },
        })
    }

    /// How many bytes of text it brings that are not known yet, also where it removes them again.
    pub const fn inserted(&self) -> usize {
        self.inserted
    }

    /// Whose writing it brings that is not known yet.
    pub const fn writers(&self) -> &BTreeSet<Writer> {
        &self.writers
    }

    pub(crate) const fn extent(&self) -> &Extent {
        &self.extent
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn into_parts(self) -> (Vec<u8>, Extent) {
        (self.bytes, self.extent)
    }
}

/// What a change is about.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Extent {
    /// How far those have come whose writing it has.
    pub(crate) reached: Known,
    removed: Removed,
}

impl Extent {
    /// Whether it removes something that `other` removes as well.
    pub(crate) fn removes_as(&self, other: &Self) -> bool {
        self.removed.meets(&other.removed)
    }
}

/// Pieces of what somebody wrote, in their order and apart from each other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Removed(Vec<Piece>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Piece {
    writer: u64,
    begins: u32,
    ends: u32,
}

impl Removed {
    fn of(mut pieces: Vec<Piece>) -> Self {
        pieces.sort_unstable();
        pieces.dedup_by(|next, before| {
            let meet = next.writer == before.writer && next.begins <= before.ends;
            if meet {
                before.ends = before.ends.max(next.ends);
            }
            meet
        });
        Self(pieces)
    }

    fn meets(&self, other: &Self) -> bool {
        let (few, many) = if self.0.len() < other.0.len() {
            (&self.0, &other.0)
        } else {
            (&other.0, &self.0)
        };
        few.iter().any(|piece| {
            let at =
                many.partition_point(|one| (one.writer, one.ends) <= (piece.writer, piece.begins));
            many.get(at)
                .is_some_and(|one| one.writer == piece.writer && one.begins < piece.ends)
        })
    }
}

/// A place in what somebody wrote.
type Place = (u64, u32);

/// A block that somebody wrote, as far as the order of the blocks goes.
#[derive(Debug, Clone, Copy)]
struct Block {
    ends: u32,
    /// The places that it stands between.
    beside: [Option<Place>; 2],
}

/// The blocks of a change.
#[derive(Debug, Default)]
struct Written {
    /// Those of each writer, in their order.
    by: HashMap<u64, Vec<Block>>,
    inserted: usize,
}

impl Written {
    fn read(reader: &mut Reader<'_>, known: &Known) -> Result<Self, ChangeRefused> {
        let mut written = Self::default();
        for _ in 0..reader.count(3)? {
            let count = reader.count(2)?;
            let writer = reader.number()?;
            let mut at = reader.short()?;
            let have = known.of(writer);
            if at > have {
                return Err(ChangeRefused::Gap);
            }
            let mut blocks = Vec::new();
            for _ in 0..count {
                let (length, beside, text) = block(reader)?;
                let ends = at.checked_add(length).filter(|ends| *ends <= MOST_WRITTEN);
                let ends = ends.ok_or(ChangeRefused::Malformed)?;
                if ends > have {
                    blocks.push(Block { ends, beside });
                    written.inserted = written.inserted.saturating_add(text);
                }
                at = ends;
            }
            if written.by.insert(writer, blocks).is_some() {
                return Err(ChangeRefused::Malformed);
            }
        }
        Ok(written)
    }

    /// Goes through the blocks in an order in which each stands on those before it, and says how far everybody
    /// has come then.
    fn followed(self, known: &Known) -> Result<HashMap<u64, u32>, ChangeRefused> {
        let mut left = self.by.values().map(Vec::len).sum::<usize>();
        let mut reached: HashMap<u64, u32> = HashMap::new();
        let mut waiting: BTreeMap<Place, BTreeSet<u64>> = BTreeMap::new();
        let mut next: Vec<u64> = self.by.keys().copied().collect();
        let mut queues: HashMap<u64, _> = self
            .by
            .into_iter()
            .map(|(writer, blocks)| (writer, blocks.into_iter().peekable()))
            .collect();
        while let Some(writer) = next.pop() {
            let Some(queue) = queues.get_mut(&writer) else {
                continue;
            };
            let mut at = reached.get(&writer).copied().unwrap_or_default();
            at = at.max(known.of(writer));
            while let Some(block) = queue.peek() {
                let missing = block.beside.into_iter().flatten().find(|(of, place)| {
                    let there = if *of == writer {
                        at
                    } else {
                        let there = reached.get(of).copied().unwrap_or_default();
                        there.max(known.of(*of))
                    };
                    *place >= there
                });
                if let Some(place) = missing {
                    waiting.entry(place).or_default().insert(writer);
                    break;
                }
                at = block.ends;
                left -= 1;
                queue.next();
            }
            reached.insert(writer, at);
            let met: Vec<Place> = waiting
                .range((writer, 0)..(writer, at))
                .map(|(place, _)| *place)
                .collect();
            for place in met {
                next.extend(waiting.remove(&place).unwrap_or_default());
            }
        }
        if left > 0 {
            return Err(ChangeRefused::Gap);
        }
        Ok(reached)
    }
}

/// The pieces that are removed.
fn removed(reader: &mut Reader<'_>) -> Result<Vec<Piece>, ChangeRefused> {
    let mut removed = Vec::new();
    let mut writers = HashSet::new();
    for _ in 0..reader.count(2)? {
        let writer = reader.number()?;
        if !writers.insert(writer) {
            return Err(ChangeRefused::Malformed);
        }
        for _ in 0..reader.count(2)? {
            let (begins, length) = (reader.short()?, reader.short()?);
            let ends = begins.checked_add(length).filter(|_| length > 0);
            removed.push(Piece {
                writer,
                begins,
                ends: ends.ok_or(ChangeRefused::Malformed)?,
            });
        }
    }
    Ok(removed)
}

/// The next block: how many places it takes, those it stands between, and how many bytes of text it has.
fn block(reader: &mut Reader<'_>) -> Result<(u32, [Option<Place>; 2], usize), ChangeRefused> {
    let first = reader.byte()?;
    let kind = first & block::KIND;
    if kind == block::SKIPPED {
        return Err(ChangeRefused::Gap);
    }
    if first & block::UNDER_A_KEY != 0 || (kind != block::DELETED && kind != block::STRING) {
        return Err(ChangeRefused::NotText);
    }
    let mut beside = [None, None];
    for (side, place) in [block::LEFT, block::RIGHT].into_iter().zip(&mut beside) {
        if first & side != 0 {
            *place = Some((reader.number()?, reader.short()?));
        }
    }
    // A block that stands between others is where they are; one that does not says it.
    if beside == [None, None] && (reader.number()? != 1 || reader.text()? != NAME) {
        return Err(ChangeRefused::NotText);
    }
    let (length, bytes) = if kind == block::DELETED {
        (reader.short()?, 0)
    } else {
        let text = reader.text()?;
        if text.contains('\r') {
            return Err(ChangeRefused::NotText);
        }
        let length = text.encode_utf16().count();
        let length = u32::try_from(length).map_err(|_| ChangeRefused::Malformed)?;
        (length, text.len())
    };
    if length == 0 {
        return Err(ChangeRefused::Malformed);
    }
    Ok((length, beside, bytes))
}

#[cfg(test)]
mod tests;
