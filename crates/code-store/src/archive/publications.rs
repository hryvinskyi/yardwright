//! Publications, from their beginning to their end.

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use yw_code_model::digest::Digest;
use yw_code_model::publication::{
    ArchiveError, AskedKind, Checked, Faults, MOST_OPEN, Moment, NewPublication, Pack, Publication,
    PublicationId, PublicationState, PublisherId, Receipt, StateRefused, Target,
};
use yw_code_model::reader::{Budget, Page};
use yw_code_model::snapshot::{Revision, Shelf};

use super::arrival::Arrival;
use super::checking;
use super::discarded::discard;
use super::failure::Outcome;
use super::targets;
use crate::codec::{Hash, Json, digest, json};
use crate::error::StoreError;
use crate::view;

/// A publication as it stands in the database.
pub(super) struct Entry {
    row: i64,
    /// What has arrived; none once it has ended.
    pub(super) view: Option<i64>,
    pub(super) announced: NewPublication,
    pub(super) told: Publication,
}

/// The columns that an entry is read from, of `publications p`.
macro_rules! entries {
    ($condition:literal) => {
        concat!(
            "SELECT p.id, p.view, p.name, p.publisher, p.announced, p.state, p.faults, p.begun,
                    p.touched FROM publications p JOIN shelves s ON s.id = p.shelf
                WHERE s.project = ?1 AND s.repository = ?2 ",
            $condition
        )
    };
}

fn entry(shelf: &Shelf, row: &Row<'_>) -> rusqlite::Result<Entry> {
    let announced: NewPublication = json(row, 4)?;
    Ok(Entry {
        row: row.get(0)?,
        view: row.get(1)?,
        told: Publication {
            id: PublicationId {
                shelf: shelf.clone(),
                name: digest(row, 2)?,
            },
            by: PublisherId(row.get(3)?),
            target: announced.target.clone(),
            revision: announced.manifest.inputs.revision.clone(),
            state: json(row, 5)?,
            faults: json(row, 6)?,
            begun: Moment(row.get(7)?),
            touched: Moment(row.get(8)?),
        },
        announced,
    })
}

/// The revisions with which branches will be compared that somebody is publishing now, each with what it
/// is published as.
pub(super) fn coming_bases(
    db: &Connection,
    shelf: &Shelf,
) -> rusqlite::Result<Vec<(Target, Revision)>> {
    let all = db
        .prepare_cached(entries!("ORDER BY p.id"))?
        .query_map(params![shelf.project, shelf.repository.as_str()], |row| {
            entry(shelf, row)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let open = all.into_iter().filter(|entry| entry.told.state.is_open());
    let bases = open.filter_map(|entry| Some((entry.announced.target, entry.announced.base?)));
    Ok(bases.collect())
}

/// The publication of an id.
pub(super) fn find(db: &Connection, id: &PublicationId) -> Outcome<Entry> {
    let of = params![
        id.shelf.project,
        id.shelf.repository.as_str(),
        Hash(id.name)
    ];
    db.prepare_cached(entries!("AND p.name = ?3"))?
        .query_row(of, |row| entry(&id.shelf, row))
        .optional()?
        .ok_or_else(|| ArchiveError::NoPublication.into())
}

impl Entry {
    /// Writes the state it is in from now on.
    pub(super) fn turn(
        &mut self,
        db: &Connection,
        state: PublicationState,
    ) -> rusqlite::Result<()> {
        self.told.state = state;
        db.prepare_cached("UPDATE publications SET state = ?2 WHERE id = ?1")?
            .execute(params![self.row, Json(state)])?;
        Ok(())
    }

    /// Ends it in a state, and drops what has arrived for it. The facts and texts stay on the shelf
    /// until the next sweep.
    pub(super) fn end(&mut self, db: &Connection, state: PublicationState) -> rusqlite::Result<()> {
        if let Some(view) = self.view {
            discard(db, view)?;
        }
        self.leave(db, state)
    }

    /// Ends it in a state, and leaves what has arrived to whoever took it over.
    pub(super) fn leave(
        &mut self,
        db: &Connection,
        state: PublicationState,
    ) -> rusqlite::Result<()> {
        self.turn(db, state)?;
        db.execute(
            "UPDATE publications SET view = NULL WHERE id = ?1",
            [self.row],
        )?;
        self.view = None;
        Ok(())
    }

    /// Writes when its publisher last did something for it.
    pub(super) fn touch(&mut self, db: &Connection, now: Moment) -> rusqlite::Result<()> {
        self.told.touched = self.told.touched.max(now);
        db.prepare_cached("UPDATE publications SET touched = max(touched, ?2) WHERE id = ?1")?
            .execute(params![self.row, now.0])?;
        Ok(())
    }

    /// Deletes what is known of it.
    pub(super) fn forget(&self, db: &Connection) -> rusqlite::Result<()> {
        db.execute("DELETE FROM publications WHERE id = ?1", [self.row])?;
        Ok(())
    }

    fn arrival(&self, db: &Connection) -> Outcome<Arrival> {
        let arrival = match self.view {
            Some(view) => Arrival::find(db, view)?,
            None => None,
        };
        arrival.ok_or_else(|| ArchiveError::from(StateRefused::Ended).into())
    }
}

pub(super) fn begin(
    db: &mut Connection,
    shelf: &Shelf,
    by: &PublisherId,
    new: &NewPublication,
    now: Moment,
) -> Outcome<Publication> {
    new.check(shelf)?;
    let content = new
        .content()
        .map_err(|error| ArchiveError::Unavailable(Box::new(error)))?;

    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row = view::make_shelf(&writing, shelf)?;
    let before: Option<(u64, Digest)> = writing
        .prepare_cached(
            "SELECT attempt, name FROM publications WHERE shelf = ?1 AND publisher = ?2
                AND content = ?3 ORDER BY attempt DESC LIMIT 1",
        )?
        .query_row(params![row, by.0, Hash(content)], |row| {
            Ok((row.get(0)?, digest(row, 1)?))
        })
        .optional()?;
    if let Some((_, name)) = before {
        let id = PublicationId {
            shelf: shelf.clone(),
            name,
        };
        let mut same = find(&writing, &id)?;
        match same.told.state {
            PublicationState::Receiving | PublicationState::Checking => {
                same.touch(&writing, now)?;
                writing.commit()?;
                return Ok(same.told);
            }
            // Its target may have got another base since then, and is to get this one again.
            PublicationState::Published { generation } => {
                if !has_other_base(&writing, row, new, generation)? {
                    return Ok(same.told);
                }
            }
            PublicationState::Refused { .. }
            | PublicationState::Abandoned
            | PublicationState::Other => {}
        }
    }
    if open(&writing, row, by)? >= MOST_OPEN {
        return Err(ArchiveError::TooManyOpen.into());
    }
    let attempt = before.map_or(0, |(attempt, _)| attempt) + 1;
    let id = PublicationId::of(shelf, by, content, attempt);
    let view = Arrival::begin(&writing, row, &new.manifest, &new.requirements)?;
    writing.execute(
        "INSERT INTO publications (shelf, name, publisher, content, attempt, announced, state,
                faults, begun, touched, view)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10)",
        params![
            row,
            Hash(id.name),
            by.0,
            Hash(content),
            attempt,
            Json(new),
            Json(PublicationState::Receiving),
            Json(Faults::default()),
            now.0,
            view
        ],
    )?;
    let begun = find(&writing, &id)?;
    writing.commit()?;
    Ok(begun.told)
}

/// Whether the target still names the generation that was published, with another base than the one
/// that is announced.
fn has_other_base(
    db: &Connection,
    shelf: i64,
    new: &NewPublication,
    published: u64,
) -> rusqlite::Result<bool> {
    let standing = targets::find(db, shelf, &new.target)?;
    let Some(standing) = standing.filter(|standing| standing.pointer.generation == published)
    else {
        return Ok(false);
    };
    let named = targets::generation(db, standing.id, published)?;
    Ok(named.is_some_and(|named| named.base != new.base))
}

/// How many publications a publisher has open on a shelf.
fn open(db: &Connection, shelf: i64, by: &PublisherId) -> rusqlite::Result<u32> {
    db.prepare_cached("SELECT count(view) FROM publications WHERE shelf = ?1 AND publisher = ?2")?
        .query_row(params![shelf, by.0], |row| row.get(0))
}

pub(super) fn receive(
    db: &mut Connection,
    id: &PublicationId,
    pack: &Pack,
    now: Moment,
) -> Outcome<Receipt> {
    let arrival = find(db, id)?.arrival(db)?;
    // Only the state at the time of writing decides.
    arrival.receive(db, pack, &|db| {
        let mut entry = find(db, id)?;
        entry.told.state.receive()?;
        entry.touch(db, now)?;
        Ok(())
    })
}

pub(super) fn missing(
    db: &mut Connection,
    id: &PublicationId,
    kind: AskedKind,
    after: Option<&Digest>,
    most: usize,
) -> Outcome<Page<Digest>> {
    let reading = db.transaction()?;
    let arrival = find(&reading, id)?.arrival(&reading)?;
    Ok(arrival.missing(&reading, kind, after, most)?)
}

pub(super) fn check(
    db: &mut Connection,
    id: &PublicationId,
    budget: &dyn Budget,
) -> Outcome<Checked> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut entry = find(&writing, id)?;
    let view = match entry.told.state {
        PublicationState::Receiving | PublicationState::Checking => entry.view,
        PublicationState::Published { .. }
        | PublicationState::Refused { .. }
        | PublicationState::Abandoned
        | PublicationState::Other => None,
    };
    let Some(view) = view else {
        return found_before(entry.told);
    };
    let checking = entry.told.state.check()?;
    entry.turn(&writing, checking)?;
    writing.commit()?;

    match checking::check(db, view, budget)? {
        Some(Checked::Refused { reason, faults }) => {
            let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut entry = find(&writing, id)?;
            if entry.told.state.is_open() {
                let refused = entry.told.state.refuse(reason)?;
                writing.execute(
                    "UPDATE publications SET faults = ?2 WHERE id = ?1",
                    params![entry.row, Json(&faults)],
                )?;
                entry.end(&writing, refused)?;
                writing.commit()?;
                return Ok(Checked::Refused { reason, faults });
            }
            found_before(entry.told)
        }
        Some(checked @ (Checked::Whole | Checked::Stopped(_))) => Ok(checked),
        // Somebody else has ended it meanwhile.
        None => found_before(find(db, id)?.told),
    }
}

/// What the check of a publication came to that has ended.
fn found_before(ended: Publication) -> Outcome<Checked> {
    match ended.state {
        PublicationState::Published { .. } => Ok(Checked::Whole),
        PublicationState::Refused { reason } => Ok(Checked::Refused {
            reason,
            faults: ended.faults,
        }),
        PublicationState::Receiving
        | PublicationState::Checking
        | PublicationState::Abandoned
        | PublicationState::Other => Err(StateRefused::Ended.into()),
    }
}

pub(super) fn abandon(db: &mut Connection, id: &PublicationId, now: Moment) -> Outcome<()> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut entry = find(&writing, id)?;
    if entry.told.state != PublicationState::Abandoned {
        let abandoned = entry.told.state.abandon()?;
        entry.touch(&writing, now)?;
        entry.end(&writing, abandoned)?;
        writing.commit()?;
    }
    Ok(())
}

pub(super) fn of_shelf(db: &Connection, shelf: &Shelf) -> Result<Vec<Publication>, StoreError> {
    let all = db
        .prepare_cached(entries!("ORDER BY p.id DESC"))?
        .query_map(params![shelf.project, shelf.repository.as_str()], |row| {
            entry(shelf, row).map(|entry| entry.told)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(all)
}
