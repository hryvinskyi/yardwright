//! Deleting what nothing holds any more.
//!
//! It is done in many short transactions, each of which finds out for itself what still holds, so that
//! publishers and readers go on meanwhile.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{Held, Moment, Retention, Swept, Target, outlived};
use yw_code_model::snapshot::{Revision, Shelf};

use super::discarded::{self, discard};
use super::failure::Outcome;
use super::publications;
use super::targets::{self, Standing, Stored};
use crate::codec::text;
use crate::{facts, texts, vectors};

/// How many facts or texts are deleted while others wait.
const AT_ONE_TIME: usize = 50;

/// How many vectors are deleted while others wait. Each is small.
const VECTORS_AT_ONE_TIME: usize = 1000;

pub(super) fn sweep(db: &mut Connection, policy: &Retention, now: Moment) -> Outcome<Swept> {
    let mut swept = Swept::default();
    for (id, shelf) in shelves(db)? {
        match policy.shelves.get(&shelf) {
            Some(kept) => {
                swept.publications += end_forgotten(db, &shelf, now)?;
                let targets = Targets {
                    policy,
                    now,
                    shelf: &shelf,
                    id,
                    keep: kept.generations,
                };
                swept.generations += targets.sweep(db)?;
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
    for some in vectors::unused(db)?.chunks(VECTORS_AT_ONE_TIME) {
        swept.vectors += write(db, |db| Ok(vectors::delete_unused(db, some)?))?;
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

/// A shelf that is named by the policy, while its targets are looked through.
struct Targets<'a> {
    policy: &'a Retention,
    now: Moment,
    shelf: &'a Shelf,
    id: i64,
    /// How many of the newest generations stay of each.
    keep: u32,
}

impl Targets<'_> {
    /// Deletes the generations that nothing holds, and the targets that have none left. The branches
    /// come first, so that the base of one that is let go goes with it.
    fn sweep(&self, db: &mut Connection) -> Outcome<u64> {
        let mut deleted = 0;
        for Standing { target, .. } in targets::all(db, self.id)? {
            while write(db, |db| self.delete_one(db, &target))? {
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    /// Deletes a generation of a target that nothing holds, and says whether there was one. The newest
    /// generation of a revision is held as long as a branch that stays is compared with it. When the
    /// target ends, the generation that it names goes last and takes the target with it.
    fn delete_one(&self, db: &Connection, target: &Target) -> Outcome<bool> {
        let Some(standing) = targets::find(db, self.id, target)? else {
            return Ok(false);
        };
        let all = targets::all_stored(db, standing.id)?;
        let mut gone = self.outlived(db, &standing, &all)?;
        if gone.is_empty() {
            return Ok(false);
        }
        let bases = self.bases(db, target)?;
        // A later generation of the same revision takes the place of an earlier one. That which the target
        // names comes before both, and it is not deleted while another one is there.
        let compared: BTreeMap<&Revision, u64> = all
            .iter()
            .filter(|one| bases.contains(&one.revision))
            .map(|one| (&one.revision, one.held.number))
            .collect();
        for number in compared.values() {
            gone.remove(number);
        }
        let named = standing.pointer.generation;
        let is_last = all.len() == 1;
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

    /// The numbers of the generations of a target that neither their age nor a lease nor its pointer
    /// keeps.
    fn outlived(
        &self,
        db: &Connection,
        standing: &Standing,
        all: &[Stored],
    ) -> Outcome<BTreeSet<u64>> {
        let held: Vec<Held> = all.iter().map(|one| one.held).collect();
        let gone = if self.is_over(db, standing)? {
            outlived(&held, None, 0, self.now)
        } else {
            let named = standing.pointer.generation;
            outlived(&held, Some(named), self.keep, self.now)
        };
        Ok(gone.into_iter().collect())
    }

    /// The revisions that branches are compared with, or will be once they are published, and that may be
    /// read from this target: from a branch those of every branch, and from the base of a branch those of
    /// that one. What only a base keeps names none itself, since two generations could keep each other for
    /// ever otherwise.
    fn bases(&self, db: &Connection, target: &Target) -> Outcome<BTreeSet<Revision>> {
        let is_compared = |other: &Target| match (other, target) {
            (Target::Branch(_), Target::Branch(_)) => true,
            (Target::Branch(branch), Target::BaseOf(of)) => branch == of,
            (Target::BaseOf(_), Target::Branch(_) | Target::BaseOf(_)) => false,
        };
        // Whoever publishes a branch may have found its base here, and does not send it.
        let coming = publications::coming_bases(db, self.shelf)?;
        let coming = coming.into_iter().filter(|(branch, _)| is_compared(branch));
        let mut bases: BTreeSet<Revision> = coming.map(|(_, base)| base).collect();
        for standing in targets::all(db, self.id)? {
            if !is_compared(&standing.target) {
                continue;
            }
            let all = targets::all_stored(db, standing.id)?;
            let gone = self.outlived(db, &standing, &all)?;
            let stay = all
                .into_iter()
                .filter(|one| !gone.contains(&one.held.number));
            bases.extend(stay.filter_map(|one| one.base));
        }
        Ok(bases)
    }

    /// Whether the time of a branch is over, or a target is the base of a branch that is not there. The
    /// base is published before its branch, and is given a day until that follows. While somebody is
    /// publishing the branch, neither is over.
    fn is_over(&self, db: &Connection, standing: &Standing) -> Outcome<bool> {
        let (branch, is_over) = match &standing.target {
            Target::Branch(branch) => {
                let used = standing.used;
                let goes = self.policy.lets_go(self.shelf, branch, used, self.now);
                (standing.target.clone(), goes)
            }
            Target::BaseOf(branch) => {
                let branch = Target::Branch(branch.clone());
                let is_there = targets::find(db, self.id, &branch)?.is_some();
                (branch, !is_there && standing.used.is_forgotten(self.now))
            }
        };
        let is_coming = || {
            let publications = publications::of_shelf(db, self.shelf)?;
            let mut open = publications.iter().filter(|one| one.state.is_open());
            Outcome::Ok(open.any(|one| one.target == branch))
        };
        Ok(is_over && !is_coming()?)
    }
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
