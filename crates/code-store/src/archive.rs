//! Snapshots that a team publishes: how they arrive, how a target turns from one to the next, and how
//! long they stay.

mod arrival;
mod asked;
mod checking;
mod discarded;
mod failure;
mod publications;
mod sweeping;
mod switching;
mod targets;

pub(crate) use arrival::Arrival;
pub(crate) use checking::check;
pub(crate) use failure::{Failed, Outcome};

use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{
    ArchiveError, AskedKind, Checked, DeclarationVectors, Manifest, Moment, NewPublication, Pack,
    PackKind, Pointer, Publication, PublicationId, Published, PublisherId, Receipt, Retention,
    SnapshotArchive, SnapshotReads, SnapshotRef, Swept, Target, TargetState, VectorSet,
    VisitVector,
};
use yw_code_model::reader::{Budget, GraphReader, Page, SymbolId};
use yw_code_model::snapshot::Shelf;

use crate::key::{ViewKey, ViewName};
use crate::reader::Reader;
use crate::store::Store;
use crate::{texts, vectors};

fn key(snapshot: &SnapshotRef) -> ViewKey {
    ViewKey {
        shelf: snapshot.shelf.clone(),
        name: ViewName::Snapshot(snapshot.snapshot),
    }
}

impl SnapshotArchive for Store {
    fn begin(
        &self,
        shelf: &Shelf,
        by: &PublisherId,
        new: &NewPublication,
        now: Moment,
    ) -> Result<Publication, ArchiveError> {
        Ok(publications::begin(
            &mut self.connect()?,
            shelf,
            by,
            new,
            now,
        )?)
    }

    fn receive(
        &self,
        id: &PublicationId,
        pack: &Pack,
        now: Moment,
    ) -> Result<Receipt, ArchiveError> {
        Ok(publications::receive(&mut self.connect()?, id, pack, now)?)
    }

    fn missing(
        &self,
        id: &PublicationId,
        kind: AskedKind,
        after: Option<&Digest>,
        most: usize,
    ) -> Result<Page<Digest>, ArchiveError> {
        Ok(publications::missing(
            &mut self.connect()?,
            id,
            kind,
            after,
            most,
        )?)
    }

    fn check(&self, id: &PublicationId, budget: &dyn Budget) -> Result<Checked, ArchiveError> {
        Ok(publications::check(&mut self.connect()?, id, budget)?)
    }

    fn publish(&self, id: &PublicationId, now: Moment) -> Result<Published, ArchiveError> {
        Ok(switching::publish(&mut self.connect()?, id, now)?)
    }

    fn abandon(&self, id: &PublicationId, now: Moment) -> Result<(), ArchiveError> {
        Ok(publications::abandon(&mut self.connect()?, id, now)?)
    }

    fn publications(&self, shelf: &Shelf) -> Result<Vec<Publication>, ArchiveError> {
        Ok(publications::of_shelf(&self.connect()?, shelf)?)
    }

    fn targets(&self, shelf: &Shelf) -> Result<Vec<TargetState>, ArchiveError> {
        Ok(targets::of_shelf(&mut self.connect()?, shelf)?)
    }

    fn go_back(
        &self,
        shelf: &Shelf,
        target: &Target,
        by: &PublisherId,
        expected: &Pointer,
        to: u64,
        now: Moment,
    ) -> Result<Pointer, ArchiveError> {
        let db = &mut self.connect()?;
        Ok(switching::go_back(
            db, shelf, target, by, expected, to, now,
        )?)
    }

    fn sweep(&self, policy: &Retention, now: Moment) -> Result<Swept, ArchiveError> {
        Ok(sweeping::sweep(&mut self.connect()?, policy, now)?)
    }

    fn lease(&self, snapshot: &SnapshotRef, until: Moment) -> Result<(), ArchiveError> {
        Ok(targets::lease(&self.connect()?, &key(snapshot), until)?)
    }
}

impl SnapshotReads for Store {
    fn reader(&self, snapshot: &SnapshotRef) -> Result<Box<dyn GraphReader + Send>, ArchiveError> {
        Ok(Box::new(Reader::open(self.connect()?, &key(snapshot))?))
    }

    fn manifest(&self, snapshot: &SnapshotRef) -> Result<Manifest, ArchiveError> {
        Ok(self.manifest(&key(snapshot))?)
    }

    fn export(
        &self,
        snapshot: &SnapshotRef,
        kind: PackKind,
        after: Option<&str>,
    ) -> Result<Option<Pack>, ArchiveError> {
        Ok(self.packs_of(&key(snapshot), kind, after)?)
    }

    fn text(
        &self,
        snapshot: &SnapshotRef,
        path: &RelativePath,
    ) -> Result<Option<Vec<u8>>, ArchiveError> {
        Ok(texts::of_file(&mut self.connect()?, &key(snapshot), path)?)
    }
}

impl DeclarationVectors for Store {
    fn set(&self, snapshot: &SnapshotRef, model: &str) -> Result<Option<VectorSet>, ArchiveError> {
        Ok(vectors::set(&mut self.connect()?, &key(snapshot), model)?)
    }

    fn describe(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        definitions: &[(SymbolId, Digest)],
        made: &[(Digest, Vec<f32>)],
    ) -> Result<Vec<Digest>, ArchiveError> {
        let (db, key) = (&mut self.connect()?, key(snapshot));
        Ok(vectors::describe(db, &key, model, definitions, made)?)
    }

    fn finish(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        set: VectorSet,
    ) -> Result<(), ArchiveError> {
        let (db, key) = (&mut self.connect()?, key(snapshot));
        Ok(vectors::finish(db, &key, model, set)?)
    }

    fn visit(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        visitor: &mut VisitVector<'_>,
    ) -> Result<Option<VectorSet>, ArchiveError> {
        let (db, key) = (&mut self.connect()?, key(snapshot));
        Ok(vectors::visit(db, &key, model, visitor)?)
    }
}
