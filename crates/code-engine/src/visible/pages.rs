//! Pages of what is left when closed rows are taken out. A page is as full as if they were not in
//! the graph, so that a short one does not tell of them.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use yw_code_model::reader::{Binding, DeclarationRow, Page, ReadError, SymbolId};

/// The least rows that a graph is asked for at once.
const AT_ONCE: usize = 200;

/// A page of rows that a graph gives in parts, each behind the last row of the one before it.
pub(super) fn read_on<T, K>(
    mut after: Option<K>,
    most: usize,
    ask: impl Fn(Option<&K>, usize) -> Result<Page<T>, ReadError>,
    key: impl Fn(&T) -> K,
    see: impl Fn(T) -> Result<Option<T>, ReadError>,
) -> Result<Page<T>, ReadError> {
    let mut seen = Vec::new();
    loop {
        let page = ask(after.as_ref(), most.saturating_add(1).max(AT_ONCE))?;
        after = page.rows.last().map(&key);
        let is_last = !page.more || after.is_none();
        for row in page.rows {
            seen.extend(see(row)?);
        }
        if is_last || seen.len() > most {
            return Ok(Page::first(seen, most));
        }
    }
}

/// A page of rows that a graph gives only from the first one on.
pub(super) fn read_more<T>(
    most: usize,
    ask: impl Fn(usize) -> Result<Page<T>, ReadError>,
    see: impl Fn(Vec<T>) -> Result<Vec<T>, ReadError>,
) -> Result<Page<T>, ReadError> {
    let mut asked = most.saturating_add(1).max(AT_ONCE);
    loop {
        let page = ask(asked)?;
        let is_last = !page.more || asked == usize::MAX;
        let seen = see(page.rows)?;
        if is_last || seen.len() > most {
            return Ok(Page::first(seen, most));
        }
        asked = asked.saturating_mul(4);
    }
}

/// The first rows of which a graph does not say whether there are more.
pub(super) fn first_of<T>(
    most: usize,
    ask: impl Fn(usize) -> Result<Vec<T>, ReadError>,
    see: impl Fn(Vec<T>) -> Result<Vec<T>, ReadError>,
) -> Result<Vec<T>, ReadError> {
    let ask = |asked| {
        let rows = ask(asked)?;
        let more = rows.len() >= asked;
        Ok(Page { rows, more })
    };
    Ok(read_more(most, ask, see)?.rows)
}

/// Bindings up to the end of those of one reference: a page never ends between two of them.
pub(crate) fn whole_references(mut rows: Vec<Binding>, most: usize) -> Page<Binding> {
    let end = match most.checked_sub(1).map(|last| rows.get(last)) {
        None => 0,
        Some(None) => rows.len(),
        Some(Some(last)) => {
            let last = last.reference;
            rows.partition_point(|binding| binding.reference <= last)
        }
    };
    let more = end < rows.len();
    rows.truncate(end);
    Page { rows, more }
}

/// Declarations that hold words, those that hold the most of them first. How rare a word is does not
/// weigh: that would tell how often it stands in closed code.
#[derive(Default)]
pub(super) struct Weighed(BTreeMap<SymbolId, (DeclarationRow, u32)>);

impl Weighed {
    pub fn add(&mut self, row: DeclarationRow) {
        let (_, words) = self.0.entry(row.id()).or_insert((row, 0));
        *words += 1;
    }

    pub fn first(self, most: usize) -> Vec<(DeclarationRow, f64)> {
        let mut rows: Vec<(DeclarationRow, u32)> = self.0.into_values().collect();
        // Rows of one weight stay in the order of their ids.
        rows.sort_by_key(|(_, words)| Reverse(*words));
        rows.truncate(most);
        rows.into_iter()
            .map(|(row, words)| (row, f64::from(words)))
            .collect()
    }
}
