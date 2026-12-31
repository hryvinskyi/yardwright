//! The weight of what a search finds.
//!
//! It is that of BM25, reckoned over the declarations of the view alone: a word that few of them hold
//! counts for more, and so does one that stands in few words. The index holds the facts of other views
//! too, and by its own weights a view would answer otherwise for what they hold.

use std::collections::{BTreeMap, HashMap};

use rusqlite::params;
use yw_code_model::facts::LocalId;
use yw_code_model::reader::{FileId, SymbolId};

use super::{Reader, statements};
use crate::codec::unreadable;
use crate::words::Asked;

/// How soon more places of one word stop to count for more, and how much a long declaration counts for
/// less. Both are the usual ones.
const FULL: f64 = 1.2;
const LENGTH: f64 = 0.75;

/// The weight of a word that half of the declarations hold, or more of them.
const LEAST: f64 = 1e-6;

/// How much a place in the name of a declaration counts. One in the names of what holds it counts once.
const OWN_NAME: u32 = 4;

/// What a view holds, as far as weights are reckoned by it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Measure {
    declarations: u32,
    /// How many words the index holds of a declaration in the middle.
    length: f64,
}

/// A declaration that a word finds.
struct Found {
    id: SymbolId,
    places: u32,
    length: u32,
}

impl Measure {
    /// How much a word counts that so many declarations hold.
    fn rarity(self, holders: usize) -> f64 {
        let holders = f64::from(u32::try_from(holders).unwrap_or(u32::MAX));
        let others = f64::from(self.declarations) - holders;
        ((others + 0.5) / (holders + 0.5)).ln().max(LEAST)
    }

    /// How much the places of a word in one declaration count, from none to a little above two.
    fn share(self, found: &Found) -> f64 {
        let places = f64::from(found.places);
        let length = f64::from(found.length) / self.length;
        places * (FULL + 1.0) / (places + FULL * (1.0 - LENGTH + LENGTH * length))
    }
}

impl Reader {
    /// The declarations that some of the words find, the best match first. Those of one weight stand in
    /// the order of their ids.
    pub(super) fn weighed(
        &self,
        words: &[String],
        most: usize,
    ) -> rusqlite::Result<Vec<(SymbolId, f64)>> {
        let mut weights = BTreeMap::<SymbolId, f64>::new();
        // One sum of the same numbers is another in another order, by its last digit.
        for word in words {
            let found = self.found(word)?;
            if found.is_empty() {
                continue;
            }
            let measure = self.measure()?;
            let rarity = measure.rarity(found.len());
            for found in &found {
                *weights.entry(found.id).or_default() += rarity * measure.share(found);
            }
        }
        let mut weights: Vec<_> = weights.into_iter().collect();
        weights.sort_by(|(_, one), (_, other)| other.total_cmp(one));
        weights.truncate(most);
        Ok(weights)
    }

    /// The declarations of the view that one word finds.
    fn found(&self, word: &str) -> rusqlite::Result<Vec<Found>> {
        let Some(asked) = Asked::of(self.view.shelf, word) else {
            return Ok(Vec::new());
        };
        let mut places = HashMap::<i64, u32>::new();
        let mut statement = self.db.prepare_cached(statements::WORD_PLACES)?;
        let mut rows = statement.query(params![asked.first, asked.last])?;
        while let Some(row) = rows.next()? {
            let place = if row.get(1)? { OWN_NAME } else { 1 };
            *places.entry(row.get(0)?).or_default() += place;
        }
        self.db
            .prepare_cached(statements::FOUND)?
            .query_map(params![self.view.id, asked.query], |row| {
                Ok(Found {
                    id: SymbolId {
                        file: FileId(row.get(0)?),
                        local: LocalId(row.get(1)?),
                    },
                    // The index found it, by letters that it makes alike or by several words.
                    places: places.get(&row.get(2)?).copied().unwrap_or(1),
                    length: length(row.get_ref(3)?.as_blob()?)?,
                })
            })?
            .collect()
    }

    /// The measure of the view, which is taken once.
    fn measure(&self) -> rusqlite::Result<Measure> {
        if let Some(measure) = self.measure.get() {
            return Ok(*measure);
        }
        let (mut declarations, mut words) = (0_u32, 0_u32);
        let mut statement = self.db.prepare_cached(statements::LENGTHS)?;
        let mut rows = statement.query([self.view.id])?;
        while let Some(row) = rows.next()? {
            declarations = declarations.saturating_add(1);
            words = words.saturating_add(length(row.get_ref(0)?.as_blob()?)?);
        }
        let measure = Measure {
            declarations,
            length: f64::from(words) / f64::from(declarations),
        };
        Ok(*self.measure.get_or_init(|| measure))
    }
}

/// How many words the index holds of a declaration: the sum of the numbers of its columns, each in
/// groups of seven bits, the highest first, with the highest bit set in all bytes but the last.
fn length(columns: &[u8]) -> rusqlite::Result<u32> {
    let (mut sum, mut number) = (0_u32, 0_u32);
    for byte in columns {
        number = number
            .checked_mul(1 << 7)
            .ok_or_else(|| unreadable("the length of a declaration has no end"))?
            | u32::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            sum = sum.saturating_add(number);
            number = 0;
        }
    }
    Ok(sum)
}
