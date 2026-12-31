//! The store, and what can be done with it.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use yw_code_model::adapter::AdapterProgram;
use yw_code_model::digest::Digest;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::publication::{PATIENCE_SECONDS, PackKind};
use yw_code_model::reader::BindingSource;
use yw_code_model::snapshot::{Revision, Shelf};

use crate::connect::{Place, Purpose};
use crate::documents::DocumentKey;
use crate::error::StoreError;
use crate::evidence::{self, BoundPair, CoveredFile, ObservedRun};
use crate::kept::used_bindings;
use crate::key::ViewKey;
use crate::reader::Reader;
use crate::report::{Bound, Pruned, SyncReport, ViewStatus};
use crate::source::{Extractor, ViewSource};
use crate::synchronise::{Order, synchronise};
use crate::view::{self, SeenFiles, View, now};
use crate::{documents, facts, kept, layout, texts, vectors};

/// That a view `v` is neither published nor of a publication that is on its way.
macro_rules! nobody_published_it {
    () => {
        "NOT EXISTS (SELECT 1 FROM generations WHERE view = v.id)
            AND NOT EXISTS (SELECT 1 FROM publications WHERE view = v.id)"
    };
}

/// Kept graphs: views of code, each of which is read and written as one whole.
///
/// It can be used from several threads, and its file from several processes. Each call takes a
/// connection of its own.
#[derive(Debug)]
pub struct Store {
    place: Place,
}

impl Store {
    /// Opens the store in a file, and makes it when there is none. Tables of an older layout become
    /// the present ones, and what was read into them is kept.
    ///
    /// # Errors
    /// [`StoreError::NewerLayout`] when a later version of the program wrote it; the file is left as
    /// it is. [`StoreError::Link`] when the path is a link. Others when it cannot be opened.
    pub fn open(path: &Path, purpose: Purpose) -> Result<Self, StoreError> {
        let place = Place::file(path, purpose)?;
        Ok(Self { place })
    }

    /// A store that ends with the process and leaves nothing behind.
    ///
    /// # Errors
    /// [`StoreError`] when there is no memory for it.
    pub fn in_memory() -> Result<Self, StoreError> {
        let place = Place::memory(Purpose::Machine)?;
        Ok(Self { place })
    }

    /// Another connection, for one call.
    pub(crate) fn connect(&self) -> Result<Connection, StoreError> {
        self.place.connect()
    }

    /// The version of the tables.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    pub fn layout_version(&self) -> Result<u32, StoreError> {
        layout::version(&self.connect()?)
    }

    /// Makes a view hold the files that its source lists. The view is made when there is none. Only
    /// what changed is read, and only what is not known is parsed.
    ///
    /// With a `base`, the facts that it names for the same content at the same path are taken without
    /// parsing the file. That is trust in whoever wrote the base: without it, its facts are not used.
    ///
    /// Others see the view as it was until all of it is written. When nothing changed, nothing of it is
    /// written; of the view of a commit it is noted that it was asked about, unless somebody else is
    /// writing.
    ///
    /// Several files are read and parsed at one time. Others can write until the first 32 MiB of facts are
    /// made, or all of them, and wait from then on until the view is written.
    ///
    /// # Errors
    /// [`StoreError::Moved`] when files changed meanwhile, [`StoreError::OtherShelf`] when the base is
    /// of another repository, and others when a file cannot be read or gives no facts. The view stays
    /// as it was.
    pub fn synchronise(
        &self,
        key: &ViewKey,
        base: Option<&ViewKey>,
        source: &dyn ViewSource,
        extractor: &dyn Extractor,
    ) -> Result<SyncReport, StoreError> {
        let order = Order {
            key,
            base,
            source,
            extractor,
            requested: false,
            allowed: None,
        };
        synchronise(&mut self.connect()?, &order)
    }

    /// Does the same for a view that this machine wrote, and deletes what programs outside said of it
    /// that are not among those allowed: with the same id, version and mark. What was resolved by such a
    /// word is forgotten with it.
    ///
    /// It is not meant for the view of a snapshot that came from somebody else. The programs that spoke of
    /// that one need not be allowed here.
    ///
    /// # Errors
    /// As [`Store::synchronise`].
    pub fn synchronise_own(
        &self,
        key: &ViewKey,
        base: Option<&ViewKey>,
        source: &dyn ViewSource,
        extractor: &dyn Extractor,
        allowed: &[AdapterProgram],
    ) -> Result<SyncReport, StoreError> {
        let order = Order {
            key,
            base,
            source,
            extractor,
            requested: false,
            allowed: Some(allowed),
        };
        synchronise(&mut self.connect()?, &order)
    }

    /// Does the same as [`Store::synchronise_own`], but parses every file, whatever is known of it, and
    /// writes all that is kept of its facts once more. Nothing that was resolved in the view stays.
    ///
    /// # Errors
    /// As [`Store::synchronise`].
    pub fn rebuild(
        &self,
        key: &ViewKey,
        source: &dyn ViewSource,
        extractor: &dyn Extractor,
        allowed: &[AdapterProgram],
    ) -> Result<SyncReport, StoreError> {
        let order = Order {
            key,
            base: None,
            source,
            extractor,
            requested: true,
            allowed: Some(allowed),
        };
        synchronise(&mut self.connect()?, &order)
    }

    /// Replaces everything that a build or a program outside said of the view, and says what of it holds.
    /// Another build stands beside it. A pair holds while both of its files, or the one when it leads
    /// outside, are in the view with the facts it names. The resolutions of a file stay when its pairs
    /// are what they were.
    ///
    /// `covered` are all files that it looked at, those without a pair among them. A file that the
    /// artifact before covered and this one does not is lost: the status tells of it until
    /// the next artifact of the build. The same artifact once more is no next one.
    ///
    /// # Errors
    /// [`StoreError::NoView`] when there is no such view, and others when it cannot be written.
    pub fn replace_bindings(
        &self,
        key: &ViewKey,
        source: &BindingSource,
        revision: &Revision,
        covered: &[CoveredFile],
        pairs: &[BoundPair],
    ) -> Result<Bound, StoreError> {
        self.write(key, |db, view| {
            let replaced = evidence::replace_bindings(db, view, source, revision, covered, pairs)?;
            kept::forget(db, view, &used_bindings(replaced.changed))?;
            Ok(replaced.bound)
        })
    }

    /// Joins what programs outside said of the view to what each of them said before. They were asked about
    /// a few places and not about whole files, so that no file counts as covered by their word. What
    /// a program said under another version or another mark is replaced, and so is what it said of another
    /// revision.
    ///
    /// `seen` are the files that the programs were asked about. What others said of the same files
    /// meanwhile stands beside it. What programs said of local files is deleted with the next change of
    /// the view.
    ///
    /// # Errors
    /// [`StoreError::Moved`] when the view has other files or packages by now, [`StoreError::NoView`]
    /// when there is no such view, and others when it cannot be written. Nothing is written then.
    pub fn add_bindings(
        &self,
        key: &ViewKey,
        seen: &SeenFiles,
        revision: &Revision,
        words: &[(BindingSource, Vec<BoundPair>)],
    ) -> Result<Vec<Bound>, StoreError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let view = View::get(&writing, key)?;
        if view.seen_files(&writing)? != *seen {
            return Err(StoreError::Moved);
        }
        let mut bound = Vec::new();
        for (source, pairs) in words {
            let added = evidence::add_bindings(&writing, view.id, source, revision, pairs)?;
            kept::forget(&writing, view.id, &used_bindings(added.changed))?;
            bound.push(added.bound);
        }
        view::seal(&writing, view.id, &key.shelf.repository)?;
        writing.commit()?;
        Ok(bound)
    }

    /// Replaces everything that a report saw, and gives the number of runs that hold in the view.
    /// Another report stands beside it. A run holds while its file is in the view with the facts it
    /// names.
    ///
    /// # Errors
    /// [`StoreError::NoView`] when there is no such view, and others when it cannot be written.
    pub fn replace_observations(
        &self,
        key: &ViewKey,
        report: &Digest,
        revision: &Revision,
        runs: &[ObservedRun],
    ) -> Result<u64, StoreError> {
        self.write(key, |db, view| {
            evidence::replace_observations(db, view, report, revision, runs)
        })
    }

    /// Replaces everything that documents say of the interfaces of the view.
    ///
    /// # Errors
    /// [`StoreError::NoView`] when there is no such view, and others when it cannot be written.
    pub fn replace_interfaces(
        &self,
        key: &ViewKey,
        interfaces: &[InterfaceFact],
    ) -> Result<(), StoreError> {
        self.write(key, |db, view| {
            view::replace_listed(db, view, PackKind::Interfaces, interfaces)
        })
    }

    /// What was made of a text of a document, by whoever reads such ones; none when it is not known.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    pub fn said_by_document(
        &self,
        shelf: &Shelf,
        key: &DocumentKey<'_>,
    ) -> Result<Option<String>, StoreError> {
        documents::get(&self.connect()?, shelf, key)
    }

    /// Keeps what was made of texts of documents, for later questions. A few texts of each document are
    /// known at one time.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    pub fn keep_said(
        &self,
        shelf: &Shelf,
        said: &[(DocumentKey<'_>, String)],
    ) -> Result<(), StoreError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (key, said) in said {
            documents::put(&writing, shelf, key, said)?;
        }
        writing.commit()?;
        Ok(())
    }

    /// Writes to a view in one transaction.
    fn write<T>(
        &self,
        key: &ViewKey,
        write: impl FnOnce(&Transaction<'_>, i64) -> rusqlite::Result<T>,
    ) -> Result<T, StoreError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let view = View::get(&writing, key)?;
        let written = write(&writing, view.id)?;
        view::seal(&writing, view.id, &key.shelf.repository)?;
        writing.commit()?;
        Ok(written)
    }

    /// What is known of a view; none when it is not kept.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    pub fn status(&self, key: &ViewKey) -> Result<Option<ViewStatus>, StoreError> {
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        Ok(match View::find(&reading, key)? {
            Some(view) => Some(view.status(&reading)?),
            None => None,
        })
    }

    /// Opens a view for reading. The reader answers from the view as it is now, until it ends.
    ///
    /// # Errors
    /// [`StoreError::NoView`] when there is no such view, and others when it cannot be read.
    pub fn reader(&self, key: &ViewKey) -> Result<Reader, StoreError> {
        Reader::open(self.connect()?, key)
    }

    /// Deletes a view and what was said of it, and does nothing when there is none. What was published
    /// stays, and what is on its way.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written; nothing is deleted then.
    pub fn forget(&self, key: &ViewKey) -> Result<(), StoreError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(view) = View::find(&writing, key)? {
            writing.execute(
                concat!(
                    "DELETE FROM views AS v WHERE v.id = ?1 AND ",
                    nobody_published_it!()
                ),
                [view.id],
            )?;
            facts::sweep(&writing, facts::MOST_UNUSED)?;
        }
        writing.commit()?;
        Ok(())
    }

    /// Deletes the views of commits of a shelf but for the `newest` of them that were synchronised last,
    /// whether or not anything had changed, and those of `besides`, however old they are. Gives the number
    /// of those that went. Every other view stays, and so does what was published.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written; nothing is deleted then.
    pub fn forget_revisions(
        &self,
        shelf: &Shelf,
        newest: usize,
        besides: &[ViewKey],
    ) -> Result<u64, StoreError> {
        let mut db = self.connect()?;
        let named: BTreeSet<String> = besides
            .iter()
            .filter(|key| key.shelf == *shelf)
            .map(|key| key.name.to_string())
            .collect();
        // Most of the time there is none, and that is told without waiting for a writer.
        if old_revisions(&db, shelf, newest, &named)?.is_empty() {
            return Ok(0);
        }
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut deleted = 0;
        for view in old_revisions(&writing, shelf, newest, &named)? {
            writing.execute("DELETE FROM views WHERE id = ?1", [view])?;
            deleted += 1;
        }
        facts::sweep(&writing, facts::MOST_UNUSED)?;
        writing.commit()?;
        Ok(deleted)
    }

    /// Deletes all views but these, and the facts that none of these holds, and gives the space back.
    /// What was published stays, and so does what is on its way: a snapshot that is being restored for a
    /// day from its beginning. The space waits for the next time when somebody reads or writes
    /// meanwhile.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written; nothing is deleted then.
    pub fn prune(&self, keep: &[ViewKey]) -> Result<Pruned, StoreError> {
        let mut db = self.connect()?;
        let pruned = delete_all_but(&mut db, keep)?;
        match give_space_back(&db) {
            Ok(()) | Err(StoreError::Busy) => Ok(pruned),
            Err(error) => Err(error),
        }
    }
}

/// The views of commits of a shelf that nobody published, but for the `newest` that were asked about last
/// and those of these names.
fn old_revisions(
    db: &Connection,
    shelf: &Shelf,
    newest: usize,
    named: &BTreeSet<String>,
) -> rusqlite::Result<Vec<i64>> {
    let mut views: Vec<(i64, String)> = db
        .prepare(concat!(
            "SELECT v.id, v.name FROM shelves s JOIN views v ON v.shelf = s.id
                WHERE s.project = ?1 AND s.repository = ?2 AND v.name GLOB 'revision:*' AND ",
            nobody_published_it!(),
            " ORDER BY v.asked DESC, v.id DESC"
        ))?
        .query_map(params![shelf.project, shelf.repository.as_str()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .skip(newest)
        .collect::<rusqlite::Result<_>>()?;
    views.retain(|(_, name)| !named.contains(name));
    Ok(views.into_iter().map(|(id, _)| id).collect())
}

fn delete_all_but(db: &mut Connection, keep: &[ViewKey]) -> Result<Pruned, StoreError> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut kept = BTreeSet::new();
    for key in keep {
        kept.extend(View::find(&writing, key)?.map(|view| view.id));
    }
    let all = writing
        .prepare(concat!(
            "SELECT v.id FROM views v WHERE ",
            nobody_published_it!(),
            // One that is being restored has no other name yet by which its key could keep it.
            " AND NOT (EXISTS (SELECT 1 FROM arrivals WHERE view = v.id) AND v.asked > ",
            now!(),
            " - 1000 * ?1)"
        ))?
        .query_map([PATIENCE_SECONDS], |row| row.get(0))?
        .collect::<rusqlite::Result<BTreeSet<i64>>>()?;
    let mut pruned = Pruned::default();
    for view in all.difference(&kept) {
        writing.execute("DELETE FROM views WHERE id = ?1", [view])?;
        pruned.views += 1;
    }
    pruned.facts = facts::sweep(&writing, 0)?;
    texts::delete_unused(&writing, &texts::unused(&writing)?)?;
    vectors::delete_unused(&writing, &vectors::unused(&writing)?)?;
    documents::forget(&writing)?;
    writing.execute(
        "DELETE FROM shelves WHERE NOT EXISTS (SELECT 1 FROM views WHERE shelf = shelves.id)
            AND NOT EXISTS (SELECT 1 FROM publications WHERE shelf = shelves.id)",
        [],
    )?;
    writing.commit()?;
    Ok(pruned)
}

fn give_space_back(db: &Connection) -> Result<(), StoreError> {
    // It is not worth waiting for: a reader may live for long.
    db.busy_timeout(Duration::ZERO)?;
    db.execute_batch("VACUUM")?;
    db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}
