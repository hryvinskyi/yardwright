//! The vectors that a model made of the texts that describe definitions.

use std::collections::BTreeSet;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use yw_code_model::digest::Digest;
use yw_code_model::facts::LocalId;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{VectorSet, VisitVector};
use yw_code_model::reader::{FileId, SymbolId};

use crate::codec::{Hash, text, unreadable};
use crate::error::StoreError;
use crate::key::ViewKey;
use crate::view::View;

/// The condition that no definition of a view has the vector `x`.
macro_rules! nobody_needs_it {
    () => {
        "NOT EXISTS (SELECT 1 FROM described WHERE vector = x.id)"
    };
}

/// The finished set of a model; none when the view has none.
pub(crate) fn set(
    db: &mut Connection,
    key: &ViewKey,
    model: &str,
) -> Result<Option<VectorSet>, StoreError> {
    let reading = db.transaction()?;
    let view = View::get(&reading, key)?;
    Ok(finished(&reading, view.id, model)?)
}

fn finished(db: &Connection, view: i64, model: &str) -> rusqlite::Result<Option<VectorSet>> {
    db.prepare_cached("SELECT left_out FROM described_views WHERE view = ?1 AND model = ?2")?
        .query_row(params![view, model], |row| {
            Ok(VectorSet {
                left_out: row.get(0)?,
            })
        })
        .optional()
}

/// Keeps vectors, each once on the shelf, and gives definitions theirs. Answers the digests of
/// which there is none.
pub(crate) fn describe(
    db: &mut Connection,
    key: &ViewKey,
    model: &str,
    definitions: &[(SymbolId, Digest)],
    made: &[(Digest, Vec<f32>)],
) -> Result<Vec<Digest>, StoreError> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let view = View::get(&writing, key)?;
    // From the first vector of another model on, the view has not all vectors of the one before.
    writing.execute(
        "DELETE FROM described_views WHERE view = ?1 AND model <> ?2",
        params![view.id, model],
    )?;
    let mut missing = Vec::new();
    {
        let mut keep = writing.prepare_cached(
            "INSERT OR IGNORE INTO vectors (shelf, model, digest, numbers) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (digest, numbers) in made {
            keep.execute(params![view.shelf, model, Hash(*digest), bytes_of(numbers)])?;
        }
        let mut give = writing.prepare_cached(
            "INSERT OR REPLACE INTO described (view, file, local, vector)
                SELECT ?1, ?2, ?3, id FROM vectors WHERE shelf = ?4 AND model = ?5 AND digest = ?6",
        )?;
        let mut known_missing = BTreeSet::new();
        for (definition, digest) in definitions {
            let (file, local) = (definition.file.0, definition.local.0);
            let given = give.execute(params![
                view.id,
                file,
                local,
                view.shelf,
                model,
                Hash(*digest)
            ])?;
            if given == 0 && known_missing.insert(*digest) {
                missing.push(*digest);
            }
        }
    }
    writing.commit()?;
    Ok(missing)
}

/// Marks the set of a model as finished.
pub(crate) fn finish(
    db: &mut Connection,
    key: &ViewKey,
    model: &str,
    set: VectorSet,
) -> Result<(), StoreError> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let view = View::get(&writing, key)?;
    writing.execute(
        "DELETE FROM described WHERE view = ?1
            AND vector IN (SELECT id FROM vectors WHERE shelf = ?2 AND model <> ?3)",
        params![view.id, view.shelf, model],
    )?;
    writing.execute(
        "INSERT OR REPLACE INTO described_views (view, model, left_out) VALUES (?1, ?2, ?3)",
        params![view.id, model, set.left_out],
    )?;
    writing.commit()?;
    Ok(())
}

/// Shows the vectors of a finished set to a visitor until it wants no more.
pub(crate) fn visit(
    db: &mut Connection,
    key: &ViewKey,
    model: &str,
    visitor: &mut VisitVector<'_>,
) -> Result<Option<VectorSet>, StoreError> {
    let reading = db.transaction()?;
    let view = View::get(&reading, key)?;
    let Some(set) = finished(&reading, view.id, model)? else {
        return Ok(None);
    };
    let mut select = reading.prepare_cached(
        "SELECT d.file, d.local, f.path, x.numbers FROM described d
            JOIN files f ON f.view = d.view AND f.id = d.file
            JOIN vectors x ON x.id = d.vector
            WHERE d.view = ?1 AND x.model = ?2 ORDER BY d.file, d.local",
    )?;
    let mut rows = select.query(params![view.id, model])?;
    let mut numbers = Vec::new();
    let mut known: Option<(FileId, RelativePath)> = None;
    while let Some(row) = rows.next()? {
        let file = FileId(row.get(0)?);
        let path = match known.take() {
            Some((before, path)) if before == file => path,
            _ => text(row, 2)?,
        };
        read(row.get_ref(3)?, &mut numbers)?;
        let definition = SymbolId {
            file,
            local: LocalId(row.get(1)?),
        };
        if visitor(definition, &path, &numbers).is_break() {
            break;
        }
        known = Some((file, path));
    }
    Ok(Some(set))
}

fn bytes_of(numbers: &[f32]) -> Vec<u8> {
    let bytes = numbers.iter().flat_map(|number| number.to_le_bytes());
    bytes.collect()
}

/// Puts the numbers of a column in the place of those that were read before.
fn read(column: ValueRef<'_>, numbers: &mut Vec<f32>) -> rusqlite::Result<()> {
    let (each, rest) = column.as_blob()?.as_chunks::<4>();
    if !rest.is_empty() {
        return Err(unreadable("a vector ends within a number"));
    }
    numbers.clear();
    numbers.extend(each.iter().map(|bytes| f32::from_le_bytes(*bytes)));
    Ok(())
}

/// The vectors that no definition has.
pub(crate) fn unused(db: &Connection) -> rusqlite::Result<Vec<i64>> {
    db.prepare_cached(concat!(
        "SELECT x.id FROM vectors x WHERE ",
        nobody_needs_it!()
    ))?
    .query_map([], |row| row.get(0))?
    .collect()
}

/// Deletes those of these vectors that no definition has by now, and says how many went.
pub(crate) fn delete_unused(db: &Connection, unused: &[i64]) -> rusqlite::Result<u64> {
    let mut delete = db.prepare_cached(concat!(
        "DELETE FROM vectors AS x WHERE x.id = ?1 AND ",
        nobody_needs_it!()
    ))?;
    let mut deleted = 0;
    for id in unused {
        deleted += u64::from(delete.execute([id])? > 0);
    }
    Ok(deleted)
}
