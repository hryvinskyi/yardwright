//! The texts of files.

use rusqlite::{Connection, params};
use yw_code_model::digest::Digest;

use crate::codec::Hash;

/// The condition that no view has the text `x`, and none that is on its way names it.
macro_rules! nobody_needs_it {
    () => {
        "NOT EXISTS (SELECT 1 FROM named n JOIN views v ON v.id = n.view
            WHERE n.digest = x.digest AND n.kind = 'texts' AND v.shelf = x.shelf)"
    };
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
