//! Targets with their generations.

use rusqlite::{Connection, OptionalExtension, Row, params};
use yw_code_model::digest::Digest;
use yw_code_model::publication::{
    Generation, Held, Moment, Move, Pointer, PublisherId, Target, TargetState,
};
use yw_code_model::reader::Coverage;
use yw_code_model::snapshot::{Layer, Revision, Shelf};

use crate::codec::{Hash, Json, Text, digest, json, text};
use crate::error::StoreError;
use crate::key::{ViewKey, ViewName};
use crate::view::{self, View};

/// A target as it stands in the database.
pub(super) struct Standing {
    pub(super) id: i64,
    pub(super) target: Target,
    pub(super) pointer: Pointer,
    /// The highest number that a generation ever had.
    pub(super) last: u64,
    /// When somebody last published as it.
    pub(super) used: Moment,
}

/// The columns of a target, of `targets t`, with the revision of the generation it names.
macro_rules! standing {
    ($condition:literal) => {
        concat!(
            "SELECT t.id, t.target, t.generation, t.moved, v.revision, t.last, t.used
                FROM targets t
                JOIN generations g ON g.target = t.id AND g.number = t.generation
                JOIN views v ON v.id = g.view WHERE t.shelf = ?1 ",
            $condition
        )
    };
}

fn standing(row: &Row<'_>) -> rusqlite::Result<Standing> {
    Ok(Standing {
        id: row.get(0)?,
        target: json(row, 1)?,
        pointer: Pointer {
            generation: row.get(2)?,
            moved: row.get(3)?,
            revision: text(row, 4)?,
        },
        last: row.get(5)?,
        used: Moment(row.get(6)?),
    })
}

/// A target of a shelf; none when nothing was published as it.
pub(super) fn find(
    db: &Connection,
    shelf: i64,
    target: &Target,
) -> rusqlite::Result<Option<Standing>> {
    db.prepare_cached(standing!("AND t.target = ?2"))?
        .query_row(params![shelf, Json(target)], standing)
        .optional()
}

/// All targets of a shelf.
pub(super) fn all(db: &Connection, shelf: i64) -> rusqlite::Result<Vec<Standing>> {
    let mut all = db
        .prepare_cached(standing!(""))?
        .query_map([shelf], standing)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    all.sort_by(|one, next| one.target.cmp(&next.target));
    Ok(all)
}

pub(super) fn of_shelf(db: &mut Connection, shelf: &Shelf) -> Result<Vec<TargetState>, StoreError> {
    let reading = db.transaction()?;
    let Some(shelf) = view::shelf(&reading, shelf)? else {
        return Ok(Vec::new());
    };
    let states = all(&reading, shelf)?.into_iter().map(|standing| {
        Ok(TargetState {
            generations: generations(&reading, standing.id)?,
            moves: moves(&reading, standing.id)?,
            target: standing.target,
            pointer: standing.pointer,
        })
    });
    Ok(states.collect::<rusqlite::Result<_>>()?)
}

fn generations(db: &Connection, target: i64) -> rusqlite::Result<Vec<Generation>> {
    db.prepare_cached(
        "SELECT g.number, v.snapshot, v.revision, g.base, v.built_at, g.files, g.bytes, g.coverage,
                g.texts
            FROM generations g JOIN views v ON v.id = g.view WHERE g.target = ?1
            ORDER BY g.number DESC",
    )?
    .query_map([target], |row| {
        Ok(Generation {
            number: row.get(0)?,
            snapshot: digest(row, 1)?,
            revision: text(row, 2)?,
            base: revision(row, 3)?,
            built_at: row.get(4)?,
            files: row.get(5)?,
            bytes: row.get(6)?,
            coverage: json(row, 7)?,
            texts: row.get(8)?,
        })
    })?
    .collect()
}

fn moves(db: &Connection, target: i64) -> rusqlite::Result<Vec<Move>> {
    db.prepare_cached(
        "SELECT moved, generation, publisher, at, replaced, out_of_order, back FROM moves
            WHERE target = ?1 ORDER BY moved DESC",
    )?
    .query_map([target], |row| {
        Ok(Move {
            moved: row.get(0)?,
            generation: row.get(1)?,
            by: PublisherId(row.get(2)?),
            at: Moment(row.get(3)?),
            replaced: revision(row, 4)?,
            out_of_order: row.get(5)?,
            back: row.get(6)?,
        })
    })?
    .collect()
}

fn revision(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Revision>> {
    let revision: Option<Text<Revision>> = row.get(column)?;
    Ok(revision.map(|Text(revision)| revision))
}

/// A generation as it stands in the database.
pub(super) struct Stored {
    pub(super) held: Held,
    pub(super) revision: Revision,
    pub(super) content: Digest,
    /// Where the revision left the default branch.
    pub(super) base: Option<Revision>,
}

/// The columns of a generation, of `generations g` with its view.
macro_rules! stored {
    ($condition:literal) => {
        concat!(
            "SELECT g.number, g.leased, v.revision, g.content, g.base
                FROM generations g JOIN views v ON v.id = g.view WHERE g.target = ?1 ",
            $condition
        )
    };
}

fn stored(row: &Row<'_>) -> rusqlite::Result<Stored> {
    let leased: Option<i64> = row.get(1)?;
    Ok(Stored {
        held: Held {
            number: row.get(0)?,
            leased_until: leased.map(Moment),
        },
        revision: text(row, 2)?,
        content: digest(row, 3)?,
        base: revision(row, 4)?,
    })
}

/// A generation of a target; none when it is gone.
pub(super) fn generation(
    db: &Connection,
    target: i64,
    number: u64,
) -> rusqlite::Result<Option<Stored>> {
    db.prepare_cached(stored!("AND g.number = ?2"))?
        .query_row(params![target, number], stored)
        .optional()
}

/// The generations of a target as far as it decides whether they stay, the oldest first.
pub(super) fn all_stored(db: &Connection, target: i64) -> rusqlite::Result<Vec<Stored>> {
    db.prepare_cached(stored!("ORDER BY g.number"))?
        .query_map([target], stored)?
        .collect()
}

/// Writes where the revision of a generation left the default branch.
pub(super) fn write_base(
    db: &Connection,
    target: i64,
    number: u64,
    base: Option<&Revision>,
) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE generations SET base = ?3 WHERE target = ?1 AND number = ?2",
        params![target, number, base.map(Revision::as_str)],
    )?;
    Ok(())
}

/// Writes a move of a pointer, and who made it.
pub(super) fn write_move(db: &Connection, target: i64, moved: &Move) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO moves VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            target,
            moved.moved,
            moved.generation,
            moved.by.0,
            moved.at.0,
            moved.replaced.as_ref().map(Revision::as_str),
            moved.out_of_order,
            moved.back
        ],
    )?;
    db.execute(
        "UPDATE targets SET generation = ?2, moved = ?3, last = max(last, ?2) WHERE id = ?1",
        params![target, moved.generation, moved.moved],
    )?;
    touch(db, target, moved.at)
}

/// Writes when somebody last published as a target.
pub(super) fn touch(db: &Connection, target: i64, now: Moment) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE targets SET used = max(used, ?2) WHERE id = ?1",
        params![target, now.0],
    )?;
    Ok(())
}

/// Lengthens the lease of a snapshot. It is asked for with every reading, and most of the time it is
/// long enough already, which is told without waiting for a writer.
pub(super) fn lease(db: &Connection, key: &ViewKey, until: Moment) -> Result<(), StoreError> {
    let view = View::get(db, key)?.id;
    let is_long_enough = db
        .prepare_cached("SELECT 1 FROM generations WHERE view = ?1 AND leased >= ?2")?
        .exists(params![view, until.0])?;
    if is_long_enough {
        return Ok(());
    }
    let changed = db
        .prepare_cached(
            "UPDATE generations SET leased = max(coalesce(leased, ?2), ?2) WHERE view = ?1",
        )?
        .execute(params![view, until.0])?;
    if changed == 0 {
        // It was swept meanwhile.
        return Err(StoreError::NoView);
    }
    Ok(())
}

/// A view that has arrived, with what makes it a generation.
pub(super) struct NewGeneration<'a> {
    pub(super) view: i64,
    pub(super) number: u64,
    pub(super) snapshot: Digest,
    pub(super) content: Digest,
    pub(super) base: Option<&'a Revision>,
    pub(super) texts: bool,
    pub(super) files: u64,
    pub(super) bytes: u64,
    pub(super) coverage: &'a Coverage,
}

/// Makes a view that has arrived a generation of a target. Nothing of its rows is written again.
pub(super) fn add_generation(
    db: &Connection,
    target: i64,
    new: &NewGeneration<'_>,
) -> rusqlite::Result<()> {
    let name = ViewName::Snapshot(new.snapshot).to_string();
    let layer = Layer::Published {
        generation: new.number,
    };
    db.execute(
        "UPDATE views SET name = ?2, layer = ?3, snapshot = ?4, change = change + 1 WHERE id = ?1",
        params![new.view, name, Json(layer), Hash(new.snapshot)],
    )?;
    db.execute("DELETE FROM arrivals WHERE view = ?1", [new.view])?;
    db.execute(
        "INSERT INTO generations VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL)",
        params![
            target,
            new.number,
            new.view,
            Hash(new.content),
            new.base.map(Revision::as_str),
            new.files,
            new.bytes,
            Json(new.coverage),
            new.texts
        ],
    )?;
    Ok(())
}
