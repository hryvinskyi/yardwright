//! Machines that publish what they have read, and the archive they publish to.

use std::path::PathBuf;

use yw_code_model::digest::Digest;
use yw_code_model::gaps::StopReason;
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{
    ArchiveError, AskedKind, Checked, Manifest, Moment, NewPublication, Pack, PackCursor, PackKind,
    PackRows, Pointer, PublicationId, Published, PublisherId, Requirements, SnapshotArchive,
    SnapshotReads, SnapshotRef, Target, TargetState, TextPart,
};
use yw_code_model::reader::{Budget, GraphReader};
use yw_code_model::snapshot::Shelf;
use yw_code_store::{Purpose, Store, ViewKey, ViewName};

use super::{Checkout, Kept, Reading, revision, view};

/// Takes as long as it takes.
pub struct Endless;

impl Budget for Endless {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

pub fn shelf(project: &str) -> Shelf {
    Shelf {
        project: project.to_owned(),
        repository: RepositoryId::parse("widgets").unwrap(),
    }
}

pub fn publisher(name: &str) -> PublisherId {
    PublisherId(name.to_owned())
}

pub fn branch(name: &str) -> Target {
    Target::Branch(name.to_owned())
}

pub fn main_branch() -> Target {
    branch("main")
}

/// A machine with a view of one commit.
pub struct Machine {
    pub kept: Kept,
    pub key: ViewKey,
    pub checkout: Checkout,
}

impl Machine {
    pub fn with(checkout: Checkout) -> Self {
        let kept = Kept::new();
        let commit = revision(checkout.commit.unwrap_or('a'));
        let key = view("local", ViewName::Revision(commit));
        kept.store
            .synchronise(&key, None, &checkout, &Reading::default())
            .unwrap();
        Self {
            kept,
            key,
            checkout,
        }
    }

    /// Files at a commit.
    pub fn at(commit: char, files: &[(&str, &str)]) -> Self {
        Self::with(Checkout {
            commit: Some(commit),
            ..Checkout::of(files)
        })
    }

    pub fn manifest(&self) -> Manifest {
        self.kept.store.manifest(&self.key).unwrap()
    }

    pub fn announce(&self, target: Target, replaces: Option<Pointer>) -> NewPublication {
        NewPublication {
            target,
            base: None,
            replaces,
            out_of_order: false,
            requirements: Requirements::default(),
            manifest: self.manifest(),
        }
    }

    /// All packs of one kind.
    pub fn packs(&self, kind: PackKind) -> Vec<Pack> {
        let mut packs = Vec::new();
        let mut after: Option<PackCursor> = None;
        loop {
            let text = after.as_ref().map(PackCursor::to_string);
            let store = &self.kept.store;
            let Some(pack) = store.packs_of(&self.key, kind, text.as_deref()).unwrap() else {
                return packs;
            };
            after = PackCursor::behind(after.as_ref(), &pack);
            packs.push(pack);
            assert!(packs.len() < 99, "{kind:?} is sent for ever");
        }
    }

    /// All packs that are announced.
    pub fn promised(&self) -> Vec<Pack> {
        let kinds = PackKind::PROMISED.into_iter();
        kinds.flat_map(|kind| self.packs(kind)).collect()
    }

    fn texts(&self, asked: &[Digest]) -> Vec<Pack> {
        let files = self.checkout.files.keys();
        let texts = files.map(|file| self.checkout.bytes(file));
        let asked = texts.filter(|text| asked.contains(&Digest::of(text)));
        let pack = |part| Pack {
            place: 0,
            rows: PackRows::Texts(vec![part]),
        };
        // Each part comes by itself, so that the parts of a long text have to wait for each other.
        let parts = asked.flat_map(|text| TextPart::cut(&text));
        parts.map(pack).collect()
    }
}

/// A server's store.
pub struct Archive {
    pub directory: tempfile::TempDir,
    pub store: Store,
}

impl Archive {
    pub fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(&directory.path().join("code.sqlite3"), Purpose::Team).unwrap();
        Self { directory, store }
    }

    pub fn file(&self) -> PathBuf {
        self.directory.path().join("code.sqlite3")
    }

    /// The same file as after a restart.
    pub fn again(&self) -> Store {
        Store::open(&self.file(), Purpose::Team).unwrap()
    }

    pub fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.file()).unwrap()
    }

    pub fn begin(&self, by: &str, new: &NewPublication) -> PublicationId {
        let begun = self
            .store
            .begin(&shelf("team"), &publisher(by), new, Moment(0));
        begun.unwrap().id
    }

    /// The digests of a kind that are still asked for.
    pub fn missing(&self, id: &PublicationId, kind: AskedKind) -> Vec<Digest> {
        let page = self.store.missing(id, kind, None, 9999).unwrap();
        assert!(!page.more);
        page.rows
    }

    /// Sends what the machine announced and what is asked for, and gives the facts that were asked for.
    pub fn send(&self, id: &PublicationId, machine: &Machine) -> Vec<Digest> {
        for pack in machine.promised() {
            self.store.receive(id, &pack, Moment(0)).unwrap();
        }
        let facts = self.missing(id, AskedKind::Facts);
        let mut packs = machine.kept.store.facts_for(&machine.key, &facts).unwrap();
        packs.extend(machine.texts(&self.missing(id, AskedKind::Texts)));
        for pack in packs {
            self.store.receive(id, &pack, Moment(0)).unwrap();
        }
        facts
    }

    /// Begins, sends and checks, so that only the switch is left.
    pub fn prepare(&self, by: &str, machine: &Machine, new: &NewPublication) -> PublicationId {
        let id = self.begin(by, new);
        self.send(&id, machine);
        assert_eq!(self.store.check(&id, &Endless).unwrap(), Checked::Whole);
        id
    }

    /// Publishes over whatever the target names.
    pub fn publish(&self, target: &Target, machine: &Machine) -> Published {
        self.publish_at(target, machine, Moment(0))
    }

    pub fn publish_at(&self, target: &Target, machine: &Machine, now: Moment) -> Published {
        let replaces = self.state(target).map(|state| state.pointer);
        let new = machine.announce(target.clone(), replaces);
        let id = self.prepare("alice", machine, &new);
        self.store.publish(&id, now).unwrap()
    }

    /// Reads a published snapshot.
    pub fn open(
        &self,
        snapshot: &SnapshotRef,
    ) -> Result<Box<dyn GraphReader + Send>, ArchiveError> {
        SnapshotReads::reader(&self.store, snapshot)
    }

    pub fn state(&self, target: &Target) -> Option<TargetState> {
        let targets = self.store.targets(&shelf("team")).unwrap();
        targets.into_iter().find(|state| state.target == *target)
    }

    /// The snapshot that a target names.
    pub fn named(&self, target: &Target) -> SnapshotRef {
        let state = self.state(target).unwrap();
        self.numbered(&state, state.pointer.generation)
    }

    /// The snapshot of one generation of a target.
    pub fn numbered(&self, state: &TargetState, number: u64) -> SnapshotRef {
        let mut generations = state.generations.iter();
        let generation = generations.find(|generation| generation.number == number);
        SnapshotRef {
            shelf: shelf("team"),
            snapshot: generation.unwrap().snapshot,
        }
    }
}
