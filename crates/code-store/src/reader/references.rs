//! The questions about references, which stand in blocks.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

use rusqlite::{OptionalExtension, Params, params};
use yw_code_model::facts::LocalId;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{Page, ReferenceId, ReferenceRow, SymbolId};

use super::{Known, Reader, statements};
use crate::blocks::{Opened, place_of};
use crate::codec::unreadable;
use crate::numbers;

/// How many blocks stay open: those of neighbouring questions, in about a megabyte.
const MOST_OPEN: usize = 256;

/// The blocks that were opened, by their id.
#[derive(Debug, Default)]
pub(super) struct Blocks(RefCell<HashMap<i64, Arc<Opened>>>);

/// A page that is not full yet.
struct Filling {
    page: Page<ReferenceRow>,
    most: usize,
}

impl Filling {
    fn of(most: usize) -> Self {
        let page = Page {
            rows: Vec::new(),
            more: false,
        };
        Self { page, most }
    }

    /// Adds references of a file, and says whether there is room for others.
    fn add(
        &mut self,
        reader: &Reader,
        of: &Known,
        ids: impl IntoIterator<Item = LocalId>,
    ) -> rusqlite::Result<bool> {
        for id in ids {
            if self.page.rows.len() == self.most {
                self.page.more = true;
                return Ok(false);
            }
            self.page.rows.push(reader.row(of, id)?);
        }
        Ok(true)
    }
}

impl Reader {
    fn known_by(&self, statement: &str, params: impl Params) -> rusqlite::Result<Option<Known>> {
        let mut statement = self.db.prepare_cached(statement)?;
        statement
            .query_row(params, |row| self.known(row))
            .optional()
    }

    fn known_file(&self, id: u64) -> rusqlite::Result<Option<Known>> {
        if let Some(known) = self.files.borrow().get(&id) {
            return Ok(Some(known.clone()));
        }
        self.known_by(statements::KNOWN, params![self.view.id, id])
    }

    /// A block of the references of a file.
    fn block(&self, of: &Known, id: i64) -> rusqlite::Result<Arc<Opened>> {
        if let Some(block) = self.blocks.0.borrow().get(&id) {
            return Ok(Arc::clone(block));
        }
        let place = of.block.and_then(|first| u32::try_from(id - first).ok());
        let missing = || unreadable("a block of references is not there");
        let place = place.ok_or_else(missing)?;
        let mut statement = self.db.prepare_cached(statements::BLOCK)?;
        let block = statement
            .query_row([id, of.facts], |row| {
                Opened::of(place, row.get_ref(0)?.as_blob()?).map_err(unreadable)
            })
            .optional()?
            .ok_or_else(missing)?;
        let block = Arc::new(block);
        let mut open = self.blocks.0.borrow_mut();
        if open.len() >= MOST_OPEN {
            open.clear();
        }
        open.insert(id, Arc::clone(&block));
        Ok(block)
    }

    /// A reference that the file has.
    fn row(&self, of: &Known, id: LocalId) -> rusqlite::Result<ReferenceRow> {
        let first = of.block.unwrap_or_default();
        let block = self.block(of, first + i64::from(place_of(id)))?;
        let reference = block.get(id).map_err(unreadable)?;
        Ok(ReferenceRow {
            file: Arc::clone(&of.file),
            reference: reference.ok_or_else(|| unreadable("a block has too few references"))?,
        })
    }

    pub(super) fn reference_of(&self, id: ReferenceId) -> rusqlite::Result<Option<ReferenceRow>> {
        self.known_file(id.file.0)?
            .filter(|known| id.local.0 < known.references)
            .map(|known| self.row(&known, id.local))
            .transpose()
    }

    /// The references of a name behind one of them.
    pub(super) fn uses_of(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> rusqlite::Result<Page<ReferenceRow>> {
        let mut filling = Filling::of(most);
        let from = after.map_or(0, |after| after.file.0);
        let mut statement = self.db.prepare_cached(statements::USES)?;
        let mut files = statement.query(params![self.view.id, self.view.shelf, name, from])?;
        while let Some(row) = files.next()? {
            let file: u64 = row.get(0)?;
            let ids = numbers::ids(row.get_ref(1)?.as_blob()?)
                .ok_or_else(|| unreadable("the ids of the references of a name are none"))?;
            let known = self
                .known_file(file)?
                .ok_or_else(|| unreadable("a file has no outline"))?;
            let passed = after.filter(|after| after.file.0 == file);
            let behind = ids
                .into_iter()
                .filter(|id| passed.is_none_or(|passed| *id > passed.local));
            if !filling.add(self, &known, behind)? {
                break;
            }
        }
        Ok(filling.page)
    }

    /// The references that a declaration makes behind one of them.
    pub(super) fn made_by(
        &self,
        source: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> rusqlite::Result<Page<ReferenceRow>> {
        let mut filling = Filling::of(most);
        let is_behind = after.is_some_and(|after| after.file > source.file);
        let Some(known) = self.known_file(source.file.0)?.filter(|_| !is_behind) else {
            return Ok(filling.page);
        };
        let passed = after.filter(|after| after.file == source.file);
        let passed = passed.map_or(-1, |after| i64::from(after.local.0));
        let mut statement = self.db.prepare_cached(statements::RUNS)?;
        let mut runs = statement.query(params![known.facts, source.local.0, passed])?;
        while let Some(row) = runs.next()? {
            let run: RangeInclusive<u32> = row.get(0)?..=row.get(1)?;
            let behind = run.filter(|id| i64::from(*id) > passed).map(LocalId);
            if !filling.add(self, &known, behind)? {
                break;
            }
        }
        Ok(filling.page)
    }

    /// The first reference that stands at an offset of a file.
    pub(super) fn reference_standing(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> rusqlite::Result<Option<ReferenceRow>> {
        let of = params![self.view.id, path.as_str()];
        let Some(known) = self.known_by(statements::KNOWN_AT, of)? else {
            return Ok(None);
        };
        let mut statement = self.db.prepare_cached(statements::BLOCKS_AT)?;
        let mut blocks = statement.query(params![known.facts, offset])?;
        while let Some(row) = blocks.next()? {
            let block = self.block(&known, row.get(0)?)?;
            if let Some(reference) = block.at(offset).map_err(unreadable)? {
                let file = known.file;
                return Ok(Some(ReferenceRow { file, reference }));
            }
        }
        Ok(None)
    }
}
