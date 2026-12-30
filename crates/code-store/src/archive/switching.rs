//! How a target turns from one generation to another: each time in one short transaction.

use rusqlite::{Connection, TransactionBehavior, params};
use yw_code_model::publication::{
    ArchiveError, Moment, Move, Pointer, PublicationId, PublicationState, Published, PublisherId,
    Refusal, StateRefused, Target,
};
use yw_code_model::snapshot::Shelf;

use super::arrival::Arrival;
use super::failure::Outcome;
use super::publications::{Entry, find};
use super::targets::{self, NewGeneration, Standing};
use crate::codec::Json;
use crate::view;

pub(super) fn publish(db: &mut Connection, id: &PublicationId, now: Moment) -> Outcome<Published> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut entry = find(&writing, id)?;
    let shelf = view::make_shelf(&writing, &id.shelf)?;
    let standing = targets::find(&writing, shelf, &entry.announced.target)?;
    match entry.told.state {
        PublicationState::Receiving | PublicationState::Checking => {}
        // Whoever did not hear the answer gets it once more.
        PublicationState::Published { generation } => {
            let standing = standing.ok_or(ArchiveError::NoGeneration)?;
            return Ok(Published {
                generation,
                pointer: standing.pointer,
                was_there: true,
            });
        }
        PublicationState::Refused {
            reason: Refusal::Moved,
        } => {
            let now = standing.map(|standing| standing.pointer);
            return Err(ArchiveError::Moved { now }.into());
        }
        PublicationState::Refused { .. }
        | PublicationState::Abandoned
        | PublicationState::Other => return Err(StateRefused::Ended.into()),
    }
    entry.touch(&writing, now)?;
    match switch(&writing, &mut entry, shelf, standing.as_ref(), now) {
        Ok(published) => {
            writing.commit()?;
            Ok(published)
        }
        Err(failed) => {
            // That the target has moved ends the publication, and has to be kept.
            if let ArchiveError::Moved { .. } = failed.0 {
                let refused = entry.told.state.refuse(Refusal::Moved)?;
                entry.end(&writing, refused)?;
                writing.commit()?;
            }
            Err(failed)
        }
    }
}

/// Makes a target name what has arrived, or leaves it when it does already. Where a branch left the
/// default one is no part of the snapshot and may be another commit after a merge, so the last one that
/// was announced counts.
fn switch(
    db: &Connection,
    entry: &mut Entry,
    shelf: i64,
    standing: Option<&Standing>,
    now: Moment,
) -> Outcome<Published> {
    let arrival = match entry.view {
        Some(view) => Arrival::find(db, view)?,
        None => None,
    };
    let arrival = arrival.ok_or(ArchiveError::NoPublication)?;
    let measure = arrival.progress.whole().ok_or(StateRefused::NotChecked)?;
    let content = arrival.manifest.digest();
    if let Some(standing) = standing {
        let number = standing.pointer.generation;
        let named = targets::generation(db, standing.id, number)?;
        if let Some(named) = named.filter(|named| named.content == content) {
            let base = entry.announced.base.as_ref();
            if named.base.as_ref() != base {
                targets::write_base(db, standing.id, number, base)?;
            }
            targets::touch(db, standing.id, now)?;
            let published = entry.told.state.publish(number)?;
            entry.end(db, published)?;
            return Ok(Published {
                generation: number,
                pointer: standing.pointer.clone(),
                was_there: true,
            });
        }
    }

    let number = standing.map_or(0, |standing| standing.last) + 1;
    let before = standing.map(|standing| &standing.pointer);
    let revision = &arrival.manifest.inputs.revision;
    let pointer = Pointer::follow(before, entry.announced.replaces.as_ref(), number, revision)?;
    let target = match standing {
        Some(standing) => standing.id,
        None => {
            db.execute(
                "INSERT INTO targets (shelf, target, generation, moved, last, used)
                    VALUES (?1, ?2, 0, 0, 0, ?3)",
                params![shelf, Json(&entry.announced.target), now.0],
            )?;
            db.last_insert_rowid()
        }
    };
    let new = NewGeneration {
        view: arrival.view,
        number,
        snapshot: arrival.manifest.generation(&entry.announced.target, number),
        content,
        base: entry.announced.base.as_ref(),
        texts: arrival.manifest.texts,
        files: measure.files,
        bytes: measure.bytes,
        coverage: &measure.coverage,
    };
    targets::add_generation(db, target, &new)?;
    let moved = Move {
        moved: pointer.moved,
        generation: number,
        by: entry.told.by.clone(),
        at: now,
        replaced: before.map(|before| before.revision.clone()),
        out_of_order: entry.announced.out_of_order,
        back: false,
    };
    targets::write_move(db, target, &moved)?;
    let published = entry.told.state.publish(number)?;
    entry.leave(db, published)?;
    Ok(Published {
        generation: number,
        pointer,
        was_there: false,
    })
}

pub(super) fn go_back(
    db: &mut Connection,
    shelf: &Shelf,
    target: &Target,
    by: &PublisherId,
    expected: &Pointer,
    to: u64,
    now: Moment,
) -> Outcome<Pointer> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let standing = match view::shelf(&writing, shelf)? {
        Some(shelf) => targets::find(&writing, shelf, target)?,
        None => None,
    };
    let Some(standing) = standing else {
        return Err(ArchiveError::Moved { now: None }.into());
    };
    let generation = targets::generation(&writing, standing.id, to)?;
    let before = standing.pointer;
    // Whoever has not seen the last move is told of it first.
    let revision = generation
        .as_ref()
        .map_or(&before.revision, |generation| &generation.revision);
    let pointer = Pointer::follow(Some(&before), Some(expected), to, revision)?;
    if generation.is_none() {
        return Err(ArchiveError::NoGeneration.into());
    }
    let moved = Move {
        moved: pointer.moved,
        generation: to,
        by: by.clone(),
        at: now,
        replaced: Some(before.revision),
        out_of_order: true,
        back: true,
    };
    targets::write_move(&writing, standing.id, &moved)?;
    writing.commit()?;
    Ok(pointer)
}
