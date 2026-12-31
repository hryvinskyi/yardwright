//! An archive that a test holds in its hands.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{
    ArchiveError, AskedKind, Checked, DeclarationVectors, Generation, Manifest, Moment, Move,
    NewPublication, Pack, PackKind, Pointer, Publication, PublicationId, PublicationState,
    Published, PublisherId, Receipt, Retention, SnapshotArchive, SnapshotReads, SnapshotRef, Swept,
    Target, TargetState, VectorSet, VisitVector,
};
use yw_code_model::reader::{Budget, Coverage, GraphReader, Page, SymbolId};
use yw_code_model::snapshot::{Layer, Revision, Shelf, Version};

use super::graphs::{Files, graph};

/// Keeps the snapshots a test puts there, and what it was asked for.
#[derive(Default)]
pub struct FakeArchive {
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    shelves: BTreeMap<Shelf, Vec<TargetState>>,
    snapshots: BTreeMap<Digest, (Files, Version)>,
    publications: Vec<Publication>,
    packs: usize,
    checks: Vec<Checked>,
    checked: usize,
    leases: BTreeMap<Digest, Moment>,
    swept: Vec<(Retention, Moment)>,
    /// The vectors that models made, by the model and the digest of the text.
    vectors: BTreeMap<(String, Digest), Vec<f32>>,
    described: BTreeMap<Digest, Described>,
}

/// Which text describes each definition of a snapshot.
struct Described {
    model: String,
    texts: BTreeMap<SymbolId, Digest>,
    finished: Option<VectorSet>,
}

impl Kept {
    fn files(&self, snapshot: &SnapshotRef) -> Result<Files, ArchiveError> {
        let found = self.snapshots.get(&snapshot.snapshot);
        Ok(found.ok_or(ArchiveError::NoSnapshot)?.0)
    }

    fn described(&mut self, snapshot: &SnapshotRef, model: &str) -> &mut Described {
        let nothing = || Described {
            model: model.to_owned(),
            texts: BTreeMap::new(),
            finished: None,
        };
        let described = self.described.entry(snapshot.snapshot);
        let described = described.or_insert_with(nothing);
        if described.model != model {
            *described = nothing();
        }
        described
    }
}

impl FakeArchive {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap()
    }

    /// Publishes the files as the next generation of a target. The files are kept with their texts.
    pub fn put(
        &self,
        shelf: &Shelf,
        target: &Target,
        revision: &Revision,
        base: Option<&Revision>,
        files: Files,
    ) -> Digest {
        let somebody = PublisherId("somebody".to_owned());
        self.put_by(&somebody, (shelf, target), (revision, base), files)
    }

    fn put_by(
        &self,
        by: &PublisherId,
        (shelf, target): (&Shelf, &Target),
        (revision, base): (&Revision, Option<&Revision>),
        files: Files,
    ) -> Digest {
        let mut kept = self.kept();
        let targets = kept.shelves.entry(shelf.clone()).or_default();
        let place = targets.iter().position(|state| state.target == *target);
        let newest = place.map_or(0, |place| targets[place].generations[0].number);
        let number = newest + 1;
        let snapshot = Digest::of(format!("{shelf:?} {target:?} {number}").as_bytes());
        let generation = Generation {
            number,
            snapshot,
            revision: revision.clone(),
            base: base.cloned(),
            built_at: None,
            files: files.len().try_into().unwrap(),
            bytes: 1,
            coverage: Coverage::default(),
            texts: true,
        };
        let moved = place.map_or(0, |place| targets[place].pointer.moved) + 1;
        let pointer = Pointer {
            generation: number,
            moved,
            revision: revision.clone(),
        };
        let step = Move {
            moved,
            generation: number,
            by: by.clone(),
            at: Moment(0),
            replaced: None,
            out_of_order: false,
            back: false,
        };
        match place {
            Some(place) => {
                let state = &mut targets[place];
                state.pointer = pointer;
                state.generations.insert(0, generation);
                state.moves.insert(0, step);
            }
            None => targets.push(TargetState {
                target: target.clone(),
                pointer,
                generations: vec![generation],
                moves: vec![step],
            }),
        }
        let version = Version {
            repository: shelf.repository.clone(),
            revision: revision.clone(),
            layer: Layer::Published { generation: number },
            snapshot,
            built_at: None,
        };
        kept.snapshots.insert(snapshot, (files, version));
        snapshot
    }

    /// Lets go of a snapshot, as a sweep does.
    pub fn drop_snapshot(&self, snapshot: Digest) {
        let mut kept = self.kept();
        kept.snapshots.remove(&snapshot);
        for targets in kept.shelves.values_mut() {
            for state in targets {
                state.generations.retain(|one| one.snapshot != snapshot);
            }
        }
    }

    /// Lets go of the vectors of a snapshot.
    pub fn drop_vectors(&self, snapshot: Digest) {
        self.kept().described.remove(&snapshot);
    }

    /// What the next checks come to, the first one first. Without any, a check finds everything whole.
    pub fn check_gives(&self, checks: &[Checked]) {
        self.kept().checks = checks.iter().rev().cloned().collect();
    }

    /// How many packs were taken.
    pub fn packs(&self) -> usize {
        self.kept().packs
    }

    /// How many pieces of a check were done.
    pub fn checked(&self) -> usize {
        self.kept().checked
    }

    /// Until when a snapshot is lent.
    pub fn lent_until(&self, snapshot: Digest) -> Option<i64> {
        self.kept().leases.get(&snapshot).map(|until| until.0)
    }

    /// The sweeps that were asked for.
    pub fn sweeps(&self) -> Vec<(Retention, Moment)> {
        self.kept().swept.clone()
    }

    fn change<T>(
        &self,
        id: &PublicationId,
        change: impl FnOnce(&mut Publication) -> T,
    ) -> Result<T, ArchiveError> {
        let mut kept = self.kept();
        let mut publications = kept.publications.iter_mut();
        let found = publications.find(|one| one.id == *id);
        found.map(change).ok_or(ArchiveError::NoPublication)
    }
}

impl SnapshotArchive for FakeArchive {
    fn begin(
        &self,
        shelf: &Shelf,
        by: &PublisherId,
        new: &NewPublication,
        now: Moment,
    ) -> Result<Publication, ArchiveError> {
        let content = Digest::of(&serde_json::to_vec(new).unwrap());
        let begun = Publication {
            id: PublicationId::of(shelf, by, content, 1),
            by: by.clone(),
            target: new.target.clone(),
            revision: new.manifest.inputs.revision.clone(),
            state: PublicationState::Receiving,
            faults: <_>::default(),
            begun: now,
            touched: now,
        };
        self.kept().publications.push(begun.clone());
        Ok(begun)
    }

    fn receive(&self, id: &PublicationId, _: &Pack, now: Moment) -> Result<Receipt, ArchiveError> {
        self.change(id, |publication| publication.touched = now)?;
        self.kept().packs += 1;
        Ok(Receipt { was_there: false })
    }

    fn missing(
        &self,
        _: &PublicationId,
        _: AskedKind,
        _: Option<&Digest>,
        _: usize,
    ) -> Result<Page<Digest>, ArchiveError> {
        let rows = vec![Digest::of(b"facts")];
        Ok(Page { rows, more: false })
    }

    fn check(&self, id: &PublicationId, _: &dyn Budget) -> Result<Checked, ArchiveError> {
        self.change(id, |publication| {
            publication.state = PublicationState::Checking;
        })?;
        let mut kept = self.kept();
        kept.checked += 1;
        Ok(kept.checks.pop().unwrap_or(Checked::Whole))
    }

    fn publish(&self, id: &PublicationId, _: Moment) -> Result<Published, ArchiveError> {
        let published = self.change(id, |publication| {
            publication.state = PublicationState::Published { generation: 1 };
            publication.clone()
        })?;
        let (target, revision) = (published.target, published.revision);
        self.put_by(&published.by, (&id.shelf, &target), (&revision, None), &[]);
        let targets = self.targets(&id.shelf)?;
        let state = targets.into_iter().find(|state| state.target == target);
        let pointer = state.unwrap().pointer;
        Ok(Published {
            generation: pointer.generation,
            pointer,
            was_there: false,
        })
    }

    fn abandon(&self, id: &PublicationId, _: Moment) -> Result<(), ArchiveError> {
        self.change(id, |publication| {
            publication.state = PublicationState::Abandoned;
        })
    }

    fn publications(&self, shelf: &Shelf) -> Result<Vec<Publication>, ArchiveError> {
        let kept = self.kept();
        let of_shelf = kept
            .publications
            .iter()
            .filter(|one| one.id.shelf == *shelf);
        Ok(of_shelf.cloned().collect())
    }

    fn targets(&self, shelf: &Shelf) -> Result<Vec<TargetState>, ArchiveError> {
        Ok(self.kept().shelves.get(shelf).cloned().unwrap_or_default())
    }

    fn go_back(
        &self,
        shelf: &Shelf,
        target: &Target,
        _: &PublisherId,
        expected: &Pointer,
        to: u64,
        _: Moment,
    ) -> Result<Pointer, ArchiveError> {
        let mut kept = self.kept();
        let states = kept.shelves.entry(shelf.clone()).or_default();
        let state = states.iter_mut().find(|state| state.target == *target);
        let state = state.ok_or(ArchiveError::NoGeneration)?;
        let generation = state.generations.iter().find(|one| one.number == to);
        let revision = generation
            .ok_or(ArchiveError::NoGeneration)?
            .revision
            .clone();
        state.pointer = Pointer::follow(Some(&state.pointer), Some(expected), to, &revision)?;
        Ok(state.pointer.clone())
    }

    fn sweep(&self, policy: &Retention, now: Moment) -> Result<Swept, ArchiveError> {
        self.kept().swept.push((policy.clone(), now));
        Ok(Swept::default())
    }

    fn lease(&self, snapshot: &SnapshotRef, until: Moment) -> Result<(), ArchiveError> {
        let mut kept = self.kept();
        if !kept.snapshots.contains_key(&snapshot.snapshot) {
            return Err(ArchiveError::NoSnapshot);
        }
        kept.leases.insert(snapshot.snapshot, until);
        Ok(())
    }
}

impl SnapshotReads for FakeArchive {
    fn reader(&self, snapshot: &SnapshotRef) -> Result<Box<dyn GraphReader + Send>, ArchiveError> {
        let kept = self.kept();
        let found = kept.snapshots.get(&snapshot.snapshot);
        let (files, version) = found.ok_or(ArchiveError::NoSnapshot)?;
        Ok(Box::new(graph(files, version.clone())))
    }

    fn manifest(&self, snapshot: &SnapshotRef) -> Result<Manifest, ArchiveError> {
        let kept = self.kept();
        let found = kept.snapshots.get(&snapshot.snapshot);
        let (_, version) = found.ok_or(ArchiveError::NoSnapshot)?;
        Ok(super::manifest(
            version.repository.as_str(),
            &version.revision,
            true,
        ))
    }

    fn export(
        &self,
        snapshot: &SnapshotRef,
        kind: PackKind,
        _: Option<&str>,
    ) -> Result<Option<Pack>, ArchiveError> {
        self.manifest(snapshot)?;
        Ok(Some(super::pack(kind)))
    }

    fn text(
        &self,
        snapshot: &SnapshotRef,
        path: &RelativePath,
    ) -> Result<Option<Vec<u8>>, ArchiveError> {
        let kept = self.kept();
        let found = kept.snapshots.get(&snapshot.snapshot);
        let (files, _) = found.ok_or(ArchiveError::NoSnapshot)?;
        let mut files = files.iter();
        let text = files.find(|(file, _)| *file == path.as_str());
        Ok(text.map(|(_, text)| text.as_bytes().to_vec()))
    }
}

impl DeclarationVectors for FakeArchive {
    fn set(&self, snapshot: &SnapshotRef, model: &str) -> Result<Option<VectorSet>, ArchiveError> {
        let kept = self.kept();
        kept.files(snapshot)?;
        let described = kept.described.get(&snapshot.snapshot);
        let described = described.filter(|described| described.model == model);
        Ok(described.and_then(|described| described.finished))
    }

    fn describe(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        definitions: &[(SymbolId, Digest)],
        made: &[(Digest, Vec<f32>)],
    ) -> Result<Vec<Digest>, ArchiveError> {
        let mut kept = self.kept();
        kept.files(snapshot)?;
        for (digest, numbers) in made {
            let key = (model.to_owned(), *digest);
            kept.vectors.insert(key, numbers.clone());
        }
        let mut missing = Vec::new();
        for (definition, digest) in definitions {
            if kept.vectors.contains_key(&(model.to_owned(), *digest)) {
                let described = kept.described(snapshot, model);
                described.texts.insert(*definition, *digest);
            } else if !missing.contains(digest) {
                missing.push(*digest);
            }
        }
        Ok(missing)
    }

    fn finish(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        set: VectorSet,
    ) -> Result<(), ArchiveError> {
        let mut kept = self.kept();
        kept.files(snapshot)?;
        kept.described(snapshot, model).finished = Some(set);
        Ok(())
    }

    fn visit(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        visitor: &mut VisitVector<'_>,
    ) -> Result<Option<VectorSet>, ArchiveError> {
        let Some(set) = self.set(snapshot, model)? else {
            return Ok(None);
        };
        let kept = self.kept();
        // The files of a graph have their ids in the order of their paths.
        let mut paths: Vec<&str> = kept
            .files(snapshot)?
            .iter()
            .map(|(path, _)| *path)
            .collect();
        paths.sort_unstable();
        for (definition, digest) in &kept.described[&snapshot.snapshot].texts {
            let path =
                RelativePath::parse(paths[usize::try_from(definition.file.0).unwrap()]).unwrap();
            let numbers = &kept.vectors[&(model.to_owned(), *digest)];
            if visitor(*definition, &path, numbers).is_break() {
                break;
            }
        }
        Ok(Some(set))
    }
}
