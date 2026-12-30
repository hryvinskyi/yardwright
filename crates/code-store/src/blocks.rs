//! The references of a file, some neighbours together in one squeezed block.
//!
//! There are more references than anything else, and neighbours say nearly the same: the receiver of one
//! holds the whole of the one before it. The id of a reference is its position, so the id alone says in
//! which block it stands and where.

use std::io;

use yw_code_model::facts::{LocalId, Reference};

use crate::lean::LeanReference;
use crate::numbers;
use crate::squeezed::{open, squeeze};

/// How many references stand in a block. It belongs to the layout. More of them take less space, and
/// one that is asked for alone takes longer.
const TOGETHER: u32 = 8;

/// Neighbouring references as they are written.
pub(crate) struct Block {
    /// Where the first of them starts.
    pub(crate) start: u32,
    /// Where the last of them ends.
    pub(crate) end: u32,
    pub(crate) rows: Vec<u8>,
}

/// The blocks of the references of a file, which stand in the order of their ids.
pub(crate) fn blocks(references: &[Reference]) -> io::Result<Vec<Block>> {
    let neighbours = references.chunk_by(|one, next| place_of(one.id) == place_of(next.id));
    neighbours.map(block).collect()
}

fn block(neighbours: &[Reference]) -> io::Result<Block> {
    let mut rows = Vec::new();
    for reference in neighbours {
        let row = serde_json::to_vec(&LeanReference::of(reference))?;
        let length = u32::try_from(row.len()).map_err(io::Error::other)?;
        numbers::write(length, &mut rows);
        rows.extend(row);
    }
    let spans = || neighbours.iter().map(|reference| reference.site.span);
    Ok(Block {
        start: spans().map(|span| span.start).min().unwrap_or_default(),
        end: spans().map(|span| span.end).max().unwrap_or_default(),
        rows: squeeze(&rows),
    })
}

/// Which block of its file a reference stands in.
pub(crate) const fn place_of(id: LocalId) -> u32 {
    id.0 / TOGETHER
}

/// A block that can be read.
#[derive(Debug)]
pub(crate) struct Opened {
    place: u32,
    /// Each reference behind its length.
    rows: Vec<u8>,
}

impl Opened {
    pub(crate) fn of(place: u32, rows: &[u8]) -> io::Result<Self> {
        let rows = open(rows)?;
        Ok(Self { place, rows })
    }

    /// The rows up to the first that is cut off.
    fn rows(&self) -> impl Iterator<Item = (LocalId, &[u8])> {
        let mut rest = self.rows.as_slice();
        let ids = (self.place.saturating_mul(TOGETHER)..).map(LocalId);
        ids.map_while(move |id| {
            let (length, behind) = numbers::read(rest)?;
            let (row, behind) = behind.split_at_checked(usize::try_from(length).ok()?)?;
            rest = behind;
            Some((id, row))
        })
    }

    /// The reference of an id; none when the block has no such row.
    pub(crate) fn get(&self, id: LocalId) -> serde_json::Result<Option<Reference>> {
        let found = self.rows().find(|(known, _)| *known == id);
        found.map(|(id, row)| read(id, row)).transpose()
    }

    /// The first reference that stands at an offset.
    pub(crate) fn at(&self, offset: u32) -> serde_json::Result<Option<Reference>> {
        for (id, row) in self.rows() {
            let reference = read(id, row)?;
            if reference.site.span.contains(offset) {
                return Ok(Some(reference));
            }
        }
        Ok(None)
    }
}

fn read(id: LocalId, row: &[u8]) -> serde_json::Result<Reference> {
    serde_json::from_slice(row).map(|lean: LeanReference<'_>| lean.with(id))
}
