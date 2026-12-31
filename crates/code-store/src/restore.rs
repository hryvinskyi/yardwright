//! Taking a snapshot that somebody published into a view of another store.

use std::error::Error;

use rusqlite::{Connection, TransactionBehavior, params};
use yw_code_model::gaps::StopReason;
use yw_code_model::publication::{
    ArchiveError, AskedKind, Checked, Manifest, Pack, PackCursor, PackKind, Requirements,
};
use yw_code_model::reader::Budget;

use crate::archive::{Arrival, Failed, Outcome, check};
use crate::error::StoreError;
use crate::key::ViewKey;
use crate::store::Store;
use crate::view::{self, View};

/// Whoever restores waits until it is done.
struct Endless;

impl Budget for Endless {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

impl Store {
    /// Makes a view of the packs of a snapshot. `fetch` gives the pack of a kind behind the text of a
    /// [`PackCursor`], the first one without it, and none when there are no more. The packs are checked
    /// as those of a publication are, and the view is there only when all of it was found whole. It
    /// takes the place of the one that the key had.
    ///
    /// The facts are somebody else's word: they are used for a file only where the view is named as
    /// its base. The texts of the files are not taken.
    ///
    /// # Errors
    /// [`ArchiveError::Unavailable`] with what `fetch` ended with, and others when a pack is not one
    /// that was announced or the store cannot be written. The view before stays then, as it does when
    /// the answer is that the snapshot is refused.
    pub fn restore<E: Into<Box<dyn Error + Send + Sync>>>(
        &self,
        key: &ViewKey,
        manifest: &Manifest,
        mut fetch: impl FnMut(PackKind, Option<&str>) -> Result<Option<Pack>, E>,
    ) -> Result<Checked, ArchiveError> {
        let manifest = Manifest {
            texts: false,
            ..manifest.clone()
        };
        manifest.check(&key.shelf)?;
        let mut db = self.connect()?;
        let view = begin(&mut db, key, &manifest)?;
        let fetch = |kind, after: Option<&PackCursor>| {
            let after = after.map(PackCursor::to_string);
            let pack = fetch(kind, after.as_deref())
                .map_err(|error| ArchiveError::Unavailable(error.into()))?;
            match pack {
                // Its place would be counted among those of the kind that was asked for.
                Some(pack) if pack.kind() != kind => Err(ArchiveError::NotAnnounced {
                    kind: pack.kind(),
                    place: pack.place,
                }),
                pack => Ok(pack),
            }
        };
        let taken = take(&mut db, view, &manifest, fetch).and_then(|checked| {
            if checked == Checked::Whole {
                replace(&mut db, key, view)?;
            }
            Ok(checked)
        });
        if !matches!(taken, Ok(Checked::Whole)) {
            // What did not become the view of the key is of no use. Whatever ended it counts, not
            // whether it could be cleared away: pruning takes the rest.
            let cleared = db.execute("DELETE FROM views WHERE id = ?1", [view]);
            if taken.is_ok() {
                cleared.map_err(StoreError::from)?;
            }
        }
        Ok(taken?)
    }
}

fn begin(db: &mut Connection, key: &ViewKey, manifest: &Manifest) -> Outcome<i64> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let shelf = view::make_shelf(&writing, &key.shelf)?;
    let view = Arrival::begin(&writing, shelf, manifest, &Requirements::default())?;
    writing.commit()?;
    Ok(view)
}

/// Fetches the packs that were announced and the facts that are not there, and checks all of it.
fn take(
    db: &mut Connection,
    view: i64,
    manifest: &Manifest,
    mut fetch: impl FnMut(PackKind, Option<&PackCursor>) -> Result<Option<Pack>, ArchiveError>,
) -> Outcome<Checked> {
    let arrival = Arrival::find(db, view)?.ok_or(ArchiveError::NoSnapshot)?;
    for kind in PackKind::PROMISED {
        let packs = manifest.packs.get(&kind).map_or(0, |summary| summary.packs);
        let mut after = None;
        for _ in 0..packs {
            let Some(pack) = fetch(kind, after.as_ref())? else {
                break;
            };
            after = PackCursor::behind(after.as_ref(), &pack);
            arrival.receive(db, &pack, &|_| Ok(()))?;
        }
    }
    let mut after = None;
    while !arrival
        .missing(db, AskedKind::Facts, None, 1)?
        .rows
        .is_empty()
    {
        let Some(pack) = fetch(PackKind::Facts, after.as_ref())? else {
            break;
        };
        let next = PackCursor::behind(after.as_ref(), &pack);
        // Whoever sends what came before already would do so for ever.
        if next <= after {
            break;
        }
        after = next;
        arrival.receive(db, &pack, &|_| Ok(()))?;
    }
    let checked = check(db, view, &Endless)?;
    checked.ok_or_else(|| Failed(ArchiveError::NoSnapshot))
}

/// Puts the view that has arrived in the place of the one that the key has.
fn replace(db: &mut Connection, key: &ViewKey, view: i64) -> Outcome<()> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(before) = View::find(&writing, key)? {
        writing.execute("DELETE FROM views WHERE id = ?1", [before.id])?;
    }
    writing.execute("DELETE FROM arrivals WHERE view = ?1", [view])?;
    writing.execute(
        "UPDATE views SET name = ?2 WHERE id = ?1",
        params![view, key.name.to_string()],
    )?;
    view::seal(&writing, view, &key.shelf.repository)?;
    writing.commit()?;
    Ok(())
}
