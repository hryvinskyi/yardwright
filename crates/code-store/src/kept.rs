//! The resolutions that are kept, and what each of them rests on.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, params};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{ReferenceId, Resolution, Used};

use crate::codec::{Json, json};

/// A resolution that is to be kept.
#[derive(Debug)]
pub(crate) struct Offered {
    pub(crate) resolution: Resolution,
    /// The files that it stands in and leads to. The ids in it mean nothing once one of them changes,
    /// whatever it says that it used.
    pub(crate) files: BTreeSet<Used>,
}

/// What a resolution used that asked for the bindings in any of these files.
pub(crate) fn used_bindings(files: BTreeSet<RelativePath>) -> BTreeSet<Used> {
    files.into_iter().map(Used::Bindings).collect()
}

/// Whether anything is kept for the view.
pub(crate) fn is_any(db: &Connection, view: i64) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM kept WHERE view = ?1)",
        [view],
        |row| row.get(0),
    )
}

/// Keeps a resolution and says so; one that is there already of the reference stays.
pub(crate) fn put(db: &Connection, view: i64, offered: &Offered) -> rusqlite::Result<bool> {
    let Offered { resolution, files } = offered;
    let ReferenceId { file, local } = resolution.reference;
    // What it used stands in rows of its own and is put back when it is read.
    let bare = Resolution {
        used: BTreeSet::new(),
        ..resolution.clone()
    };
    let new = db
        .prepare_cached(
            "INSERT OR IGNORE INTO kept (view, file, reference, resolution) VALUES (?1, ?2, ?3, ?4)",
        )?
        .execute(params![view, file.0, local.0, Json(bare)])?;
    if new == 0 {
        return Ok(false);
    }
    let kept = db.last_insert_rowid();
    let mut ground =
        db.prepare_cached("INSERT OR IGNORE INTO grounds (view, used) VALUES (?1, ?2)")?;
    let mut rest = db.prepare_cached(
        "INSERT INTO kept_on SELECT id, ?3, ?4 FROM grounds WHERE view = ?1 AND used = ?2",
    )?;
    let told = resolution.used.iter().map(|used| (used, true));
    let noted = files.difference(&resolution.used).map(|used| (used, false));
    for (used, told) in told.chain(noted) {
        ground.execute(params![view, Json(used)])?;
        rest.execute(params![view, Json(used), kept, told])?;
    }
    Ok(true)
}

/// The resolution that is kept of a reference.
pub(crate) fn get(
    db: &Connection,
    view: i64,
    reference: ReferenceId,
) -> rusqlite::Result<Option<Resolution>> {
    let found: Option<(i64, Resolution)> = db
        .prepare_cached(
            "SELECT id, resolution FROM kept WHERE view = ?1 AND file = ?2 AND reference = ?3",
        )?
        .query_row(params![view, reference.file.0, reference.local.0], |row| {
            Ok((row.get(0)?, json(row, 1)?))
        })
        .optional()?;
    let Some((kept, mut resolution)) = found else {
        return Ok(None);
    };
    resolution.used = db
        .prepare_cached(
            "SELECT g.used FROM kept_on k JOIN grounds g ON g.id = k.ground
                WHERE k.kept = ?1 AND k.told",
        )?
        .query_map([kept], |row| json(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(resolution))
}

/// Drops the resolutions of the view that rest on any of these, and says in how many files they stood.
pub(crate) fn forget(
    db: &Connection,
    view: i64,
    changed: &BTreeSet<Used>,
) -> rusqlite::Result<u64> {
    // Each is compared by the text it is kept as.
    let changed = changed
        .iter()
        .map(serde_json::to_string)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    db.execute_batch("CREATE TEMP TABLE IF NOT EXISTS fallen (id INTEGER PRIMARY KEY)")?;
    db.execute(
        "INSERT OR IGNORE INTO temp.fallen SELECT k.kept
            FROM json_each(?2) c CROSS JOIN grounds g ON g.view = ?1 AND g.used = c.value
            CROSS JOIN kept_on k ON k.ground = g.id",
        params![view, Json(&changed)],
    )?;
    let files = db.query_row(
        "SELECT count(DISTINCT file) FROM kept WHERE id IN (SELECT id FROM temp.fallen)",
        [],
        |row| row.get(0),
    )?;
    db.execute(
        "DELETE FROM kept WHERE id IN (SELECT id FROM temp.fallen)",
        [],
    )?;
    db.execute("DELETE FROM temp.fallen", [])?;
    db.execute(
        "DELETE FROM grounds WHERE view = ?1
            AND NOT EXISTS (SELECT 1 FROM kept_on WHERE ground = grounds.id)",
        [view],
    )?;
    Ok(files)
}

/// Drops all resolutions of the view, and says in how many files they stood.
pub(crate) fn forget_all(db: &Connection, view: i64) -> rusqlite::Result<u64> {
    let files = db.query_row(
        "SELECT count(DISTINCT file) FROM kept WHERE view = ?1",
        [view],
        |row| row.get(0),
    )?;
    db.execute("DELETE FROM kept WHERE view = ?1", [view])?;
    db.execute("DELETE FROM grounds WHERE view = ?1", [view])?;
    Ok(files)
}
