//! The texts of files.

use std::io;

use rusqlite::{Connection, OptionalExtension, params};
use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{MOST_PART_BYTES, MOST_PARTS};

use crate::codec::Hash;
use crate::error::StoreError;
use crate::key::ViewKey;
use crate::packed::unpack_bytes;
use crate::view::View;

/// The condition that no view has the text `x`, and none that is on its way names it.
macro_rules! nobody_needs_it {
    () => {
        "NOT EXISTS (SELECT 1 FROM named n JOIN views v ON v.id = n.view
            WHERE n.digest = x.digest AND n.kind = 'texts' AND v.shelf = x.shelf)"
    };
}

/// A text that is kept, as it arrived. None is longer than its parts can be.
pub(crate) fn read(deflated: &[u8]) -> io::Result<Vec<u8>> {
    let parts = usize::try_from(MOST_PARTS).unwrap_or(usize::MAX);
    unpack_bytes(deflated, MOST_PART_BYTES.saturating_mul(parts))
}

/// The text of a file of a view; none when the view has no such file, or none of its texts. That the
/// shelf has the text for somebody else says nothing here.
pub(crate) fn of_file(
    db: &mut Connection,
    key: &ViewKey,
    path: &RelativePath,
) -> Result<Option<Vec<u8>>, StoreError> {
    let reading = db.transaction()?;
    let view = View::get(&reading, key)?;
    let deflated: Option<Vec<u8>> = reading
        .prepare_cached(
            "SELECT x.text FROM files f
                JOIN named n ON n.view = f.view AND n.kind = 'texts' AND n.digest = f.content
                JOIN texts x ON x.shelf = ?2 AND x.digest = n.digest
                WHERE f.view = ?1 AND f.path = ?3",
        )?
        .query_row(params![view.id, view.shelf, path.as_str()], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(deflated.as_deref().map(read).transpose()?)
}

/// Keeps a text, deflated, once on its shelf.
pub(crate) fn put(
    db: &Connection,
    shelf: i64,
    digest: Digest,
    deflated: &[u8],
) -> rusqlite::Result<()> {
    db.prepare_cached("INSERT OR IGNORE INTO texts (shelf, digest, text) VALUES (?1, ?2, ?3)")?
        .execute(params![shelf, Hash(digest), deflated])?;
    Ok(())
}

/// The texts that nothing needs.
pub(crate) fn unused(db: &Connection) -> rusqlite::Result<Vec<i64>> {
    db.prepare_cached(concat!(
        "SELECT x.id FROM texts x WHERE ",
        nobody_needs_it!()
    ))?
    .query_map([], |row| row.get(0))?
    .collect()
}

/// Deletes those of these texts that nothing needs by now, and says how many went.
pub(crate) fn delete_unused(db: &Connection, unused: &[i64]) -> rusqlite::Result<u64> {
    let mut delete = db.prepare_cached(concat!(
        "DELETE FROM texts AS x WHERE x.id = ?1 AND ",
        nobody_needs_it!()
    ))?;
    let mut deleted = 0;
    for id in unused {
        deleted += u64::from(delete.execute([id])? > 0);
    }
    Ok(deleted)
}
