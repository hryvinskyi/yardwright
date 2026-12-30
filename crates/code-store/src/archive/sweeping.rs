//! Deleting what nothing holds any more.
//!
//! It is done in many short transactions, each of which finds out for itself what still holds, so that
//! publishers and readers go on meanwhile.

use std::collections::BTreeMap;

use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{Moment, Retention, Swept, Target, outlived};
use yw_code_model::snapshot::Shelf;

use super::discarded::{self, discard};
use super::failure::Outcome;
use super::publications;
use super::targets::{self, Standing};
use crate::codec::text;
use crate::{facts, texts};

/// How many facts or texts are deleted while others wait.
const AT_ONE_TIME: usize = 50;

pub(super) fn sweep(db: &mut Connection, policy: &Retention, now: Moment) -> Outcome<Swept> {
    let mut swept = Swept::default();
    for (id, shelf) in shelves(db)? {
        match policy.shelves.get(&shelf) {
            Some(keep) => {
                swept.publications += end_forgotten(db, &shelf, now)?;
                swept.generations += delete_outlived(db, id, *keep, now)?;
            }
            None => close_shelf(db, id, now)?,
        }
    }
    let closed = closed_shelves(db)?;
    for shelf in &closed {
        write(db, |db| empty_shelf(db, *shelf))?;
    }
    discarded::delete_all(db)?;
    for some in facts::unused(db, 0)?.chunks(AT_ONE_TIME) {
        swept.facts += write(db, |db| Ok(facts::delete_unused(db, some)?))?;
    }
    for some in texts::unused(db)?.chunks(AT_ONE_TIME) {
        swept.texts += write(db, |db| Ok(texts::delete_unused(db, some)?))?;
    }
    for shelf in closed {
        db.execute("DELETE FROM shelves WHERE id = ?1", [shelf])?;
        swept.shelves += 1;
    }
    Ok(swept)
}

fn write<T>(db: &mut Connection, write: impl FnOnce(&Transaction<'_>) -> Outcome<T>) -> Outcome<T> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let written = write(&writing)?;
    writing.commit()?;
    Ok(written)
}

fn shelves(db: &Connection) -> rusqlite::Result<BTreeMap<i64, Shelf>> {
    db.prepare("SELECT id, project, repository FROM shelves WHERE repository <> ''")?
        .query_map([], |row| {
            let repository: RepositoryId = text(row, 2)?;
            let project = row.get(1)?;
            Ok((
                row.get(0)?,
                Shelf {
                    project,
                    repository,
                },
            ))
        })?
        .collect()
}

/// Gives up the publications that nobody touched for a day, and forgets those that ended that long
/// ago. Gives the number of the first.
fn end_forgotten(db: &mut Connection, shelf: &Shelf, now: Moment) -> Outcome<u64> {
    let mut given_up = 0;
    for old in publications::of_shelf(db, shelf)? {
        if !old.touched.is_forgotten(now) {
            continue;
        }
        given_up += write(db, |db| {
            let mut entry = publications::find(db, &old.id)?;
            if !entry.told.touched.is_forgotten(now) {
                return Ok(0);
            }
            if entry.told.state.is_open() {
                let abandoned = entry.told.state.abandon()?;
                entry.touch(db, now)?;
                entry.end(db, abandoned)?;
                return Ok(1);
            }
            entry.forget(db)?;
            Ok(0)
        })?;
    }
    Ok(given_up)
}

/// Deletes the generations of a shelf that nothing holds, and the targets that have none left.
fn delete_outlived(db: &mut Connection, shelf: i64, keep: u32, now: Moment) -> Outcome<u64> {
    let mut deleted = 0;
    for Standing { target, .. } in targets::all(db, shelf)? {
        while write(db, |db| delete_one(db, shelf, &target, keep, now))? {
            deleted += 1;
        }
    }
    Ok(deleted)
}

/// Deletes a generation of a target that nothing holds, and says whether there was one. The one that the
/// target names goes last and takes the target with it.
fn delete_one(
    db: &Connection,
    shelf: i64,
    target: &Target,
    keep: u32,
    now: Moment,
) -> Outcome<bool> {
    let Some(standing) = targets::find(db, shelf, target)? else {
        return Ok(false);
    };
    let held = targets::held(db, standing.id)?;
    let named = standing.pointer.generation;
    let gone = if is_base_of_nothing(db, shelf, &standing, now)? {
        outlived(&held, None, 0, now)
    } else {
        outlived(&held, Some(named), keep, now)
    };
    let is_last = held.len() == 1;
    let Some(number) = gone.into_iter().find(|gone| *gone != named || is_last) else {
        return Ok(false);
    };
    let view = db.query_row(
        "SELECT view FROM generations WHERE target = ?1 AND number = ?2",
        params![standing.id, number],
        |row| row.get(0),
    )?;
    discard(db, view)?;
    if is_last {
        db.execute("DELETE FROM targets WHERE id = ?1", [standing.id])?;
    }
    Ok(true)
}

/// Whether a target is the base of a branch that has no generation. The base is published before its
/// branch, and is given a day until that follows.
fn is_base_of_nothing(
    db: &Connection,
    shelf: i64,
    standing: &Standing,
    now: Moment,
) -> rusqlite::Result<bool> {
    let branch = match &standing.target {
        Target::Branch(_) => return Ok(false),
        Target::BaseOf(branch) => Target::Branch(branch.clone()),
    };
    if targets::find(db, shelf, &branch)?.is_some() {
        return Ok(false);
    }
    let moved: i64 = db.query_row(
        "SELECT max(at) FROM moves WHERE target = ?1",
        [standing.id],
        |row| row.get(0),
    )?;
    Ok(Moment(moved).is_forgotten(now))
}

/// Takes the name of a shelf away, so that nothing on it is found any more, unless it was used since the
/// names of the shelves were listed. What is on it can then go bit by bit, whoever comes to it.
fn close_shelf(db: &mut Connection, shelf: i64, now: Moment) -> Outcome<()> {
    write(db, |db| {
        db.execute(
            "UPDATE shelves SET project = id, repository = '' WHERE id = ?1 AND NOT EXISTS
                (SELECT 1 FROM publications WHERE shelf = ?1 AND touched >= ?2)",
            [shelf, now.0],
        )?;
        Ok(())
    })
}

/// The shelves that have no name any more, those among them that an earlier sweep did not finish.
fn closed_shelves(db: &Connection) -> rusqlite::Result<Vec<i64>> {
    db.prepare("SELECT id FROM shelves WHERE repository = ''")?
        .query_map([], |row| row.get(0))?
        .collect()
}

/// Takes everything from a shelf that needs its facts and texts.
fn empty_shelf(db: &Connection, shelf: i64) -> Outcome<()> {
    let views = db
        .prepare("SELECT id FROM views WHERE shelf = ?1")?
        .query_map([shelf], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for view in views {
        discard(db, view)?;
    }
    db.execute("DELETE FROM targets WHERE shelf = ?1", [shelf])?;
    db.execute("DELETE FROM publications WHERE shelf = ?1", [shelf])?;
    Ok(())
}
