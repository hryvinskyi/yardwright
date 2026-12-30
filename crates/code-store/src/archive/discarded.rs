//! Views that nobody finds any more. What they hold may be a lot, and is deleted bit by bit while
//! others go on.

use rusqlite::{Connection, params};

/// What a view holds many of, each with how many go while others wait. The files that evidence speaks
/// of take the evidence with them.
const PARTS: [&str; 6] = [
    "DELETE FROM bound_files WHERE id IN
        (SELECT id FROM bound_files WHERE view = ?1 LIMIT 100)",
    "DELETE FROM files WHERE view = ?1 AND id IN
        (SELECT id FROM files WHERE view = ?1 LIMIT 2000)",
    "DELETE FROM described WHERE view = ?1 AND (file, local) IN
        (SELECT file, local FROM described WHERE view = ?1 LIMIT 5000)",
    "DELETE FROM named WHERE view = ?1 AND (kind, digest) IN
        (SELECT kind, digest FROM named WHERE view = ?1 LIMIT 5000)",
    "DELETE FROM arrived WHERE rowid IN
        (SELECT rowid FROM arrived WHERE view = ?1 LIMIT 10)",
    "DELETE FROM parts WHERE rowid IN
        (SELECT rowid FROM parts WHERE view = ?1 LIMIT 10)",
];

/// Takes a view away from whoever would find it by its name, as a generation or as an arrival.
pub(super) fn discard(db: &Connection, view: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE views SET name = 'discarded:' || id WHERE id = ?1",
        [view],
    )?;
    db.execute("DELETE FROM arrivals WHERE view = ?1", [view])?;
    db.execute("DELETE FROM generations WHERE view = ?1", [view])?;
    Ok(())
}

/// Deletes the views that were discarded, those among them that an earlier sweep did not finish.
pub(super) fn delete_all(db: &Connection) -> rusqlite::Result<()> {
    let discarded = db
        .prepare("SELECT id FROM views WHERE name GLOB 'discarded:*'")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for view in discarded {
        for part in PARTS {
            while db.prepare_cached(part)?.execute(params![view])? > 0 {}
        }
        db.execute("DELETE FROM views WHERE id = ?1", [view])?;
    }
    Ok(())
}
