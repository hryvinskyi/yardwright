//! A commit that one clone publishes and another one restores under its local files.

use std::collections::BTreeMap;

use yw_code_graph::{Distrust, Order, PublishedState, RestoreError, View};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::Confidence;
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{Manifest, Pack, PackKind, PackRows, Target};
use yw_code_model::snapshot::{Layer, Revision, Shelf, Version};
use yw_code_store::{Purpose, Store, ViewKey, ViewName};

use crate::builds::{Build, DEFINITION, UTF8, document, occurrence};
use crate::support::{Checkout, label, path};

const MAIL: &str = "pub struct Mail;\nimpl Mail { pub fn send(&self) {} }\n";

/// Only a build knows where the call leads.
const RUN: &str = "pub fn odd() { made!().send(); }\n";

/// Every pack of a snapshot, and the name that the catalogue has for it.
struct Sent {
    published: PublishedState,
    manifest: Manifest,
    packs: BTreeMap<PackKind, Vec<Pack>>,
}

impl Sent {
    fn of(checkout: &Checkout, revision: &str) -> Self {
        let revision = Revision::parse(revision).unwrap();
        let view = View::Revision(revision.to_string());
        checkout.graph.synchronise(&view).unwrap();
        let widgets = RepositoryId::parse("widgets").unwrap();
        let snapshot = checkout.graph.snapshot(&revision, &widgets, false).unwrap();
        let mut packs: BTreeMap<PackKind, Vec<Pack>> = BTreeMap::new();
        for pack in snapshot.promised() {
            let pack = pack.unwrap();
            packs.entry(pack.kind()).or_default().push(pack);
        }
        let files = packs[&PackKind::Files].iter().flat_map(|pack| {
            let PackRows::Files(files) = &pack.rows else {
                panic!("{:?}", pack.kind());
            };
            files.iter().map(|file| file.facts)
        });
        let mut facts: Vec<Digest> = files.collect();
        facts.sort();
        facts.dedup();
        packs.insert(PackKind::Facts, snapshot.facts(&facts).unwrap());
        Self::named(snapshot.manifest().clone(), revision, packs)
    }

    /// The snapshot as the first generation of `main`, of this revision.
    fn named(
        mut manifest: Manifest,
        revision: Revision,
        packs: BTreeMap<PackKind, Vec<Pack>>,
    ) -> Self {
        manifest.inputs.revision = revision.clone();
        let target = Target::Branch("main".to_owned());
        let version = Version {
            repository: manifest.inputs.repository.clone(),
            revision,
            layer: Layer::Published { generation: 1 },
            snapshot: manifest.generation(&target, 1),
            built_at: None,
        };
        Self {
            published: PublishedState { target, version },
            manifest,
            packs,
        }
    }

    fn restored_in(&self, checkout: &Checkout) -> Result<(), RestoreError<String>> {
        let mut sent: BTreeMap<PackKind, usize> = BTreeMap::new();
        let manifest = self.manifest.clone();
        let graph = &checkout.graph;
        graph.restore(&self.published, manifest, |kind, _| {
            let next = sent.entry(kind).or_default();
            let pack = self.packs.get(&kind).and_then(|packs| packs.get(*next));
            *next += 1;
            Ok(pack.cloned())
        })
    }
}

/// A clone of what a checkout has committed.
fn clone_of(checkout: &Checkout) -> Checkout {
    let clone = Checkout::new();
    let from = checkout.temp.path().join("repo");
    clone.git(&["fetch", "-q", from.to_str().unwrap(), "HEAD"]);
    clone.git(&["reset", "-q", "--hard", "FETCH_HEAD"]);
    clone
}

fn post() -> Checkout {
    Checkout::of(&[
        (
            "Cargo.toml",
            "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", "mod mail;\nmod run;\n"),
        ("src/mail.rs", MAIL),
        ("src/run.rs", RUN),
    ])
}

#[test]
fn local_files_take_the_facts_of_a_restored_snapshot_and_a_commit_never_does() {
    let publisher = post();
    let revision = publisher.commit();
    let sent = Sent::of(&publisher, &revision);
    let reader = clone_of(&publisher);
    sent.restored_in(&reader).unwrap();
    reader.write("src/run.rs", "pub fn odd() {}\n");
    let did = reader.graph.synchronise(&View::Working).unwrap().did;
    assert_eq!((did.parsed, did.from_base), (1, 2), "{did:?}");
    let over = reader.graph.over(&View::Working).unwrap().unwrap();
    assert_eq!(over.published, sent.published);
    assert_eq!((over.head, over.differing), (Order::Same, 1));

    // Pruning leaves what the local files lie on.
    reader.graph.prune(&View::Working).unwrap();
    reader.write("src/run.rs", RUN);
    let did = reader.graph.synchronise(&View::Working).unwrap().did;
    assert_eq!((did.parsed, did.from_base), (0, 3), "{did:?}");

    // What is said of a commit can be published, so that this machine reads all of it.
    let head = View::Revision("HEAD".to_owned());
    let did = reader.graph.synchronise(&head).unwrap().did;
    assert_eq!((did.parsed, did.from_base), (3, 0), "{did:?}");
    assert_eq!(reader.graph.over(&head).unwrap(), None);
}

#[test]
fn a_restored_snapshot_goes_once_another_one_took_its_place() {
    let publisher = post();
    let first = publisher.commit();
    let first_sent = Sent::of(&publisher, &first);
    publisher.write("src/run.rs", "pub fn odd() {}\n");
    let second = publisher.commit();
    let reader = clone_of(&publisher);
    first_sent.restored_in(&reader).unwrap();
    Sent::of(&publisher, &second).restored_in(&reader).unwrap();
    let index = reader.cache().join("graph.sqlite3");
    let store = Store::open(&index, Purpose::Machine).unwrap();
    let is_kept = |revision: &str| {
        let shelf = Shelf {
            project: "local".into(),
            repository: RepositoryId::parse("local").unwrap(),
        };
        let name = ViewName::Base(Revision::parse(revision).unwrap());
        store.status(&ViewKey { shelf, name }).unwrap().is_some()
    };
    assert_eq!([&first, &second].map(|one| is_kept(one)), [false, true]);
}

#[test]
fn the_word_of_a_build_in_a_restored_snapshot_counts_for_the_files_it_saw() {
    let publisher = post();
    let revision = publisher.commit();
    let mail = "tool cargo post 0.1.0 mail/Mail#send().";
    let defined = occurrence(MAIL, "send", 0, UTF8, mail, DEFINITION);
    let called = occurrence(RUN, "send", 0, UTF8, mail, 0);
    let documents = [
        document("src/mail.rs", UTF8, vec![defined]),
        document("src/run.rs", UTF8, vec![called]),
    ];
    let build = Build::new(&publisher, "debug", &revision, &documents);
    assert_eq!(build.import(&publisher).unwrap().bindings, 1);
    let reader = clone_of(&publisher);
    Sent::of(&publisher, &revision)
        .restored_in(&reader)
        .unwrap();
    let callers = || {
        let answer = reader.explore("Mail::send");
        let links = answer.result.links.iter();
        let of_mail = links.filter(|link| label(link.to()).ends_with("send"));
        let sure: Vec<_> = of_mail.map(|link| link.confidence()).collect();
        sure
    };
    assert_eq!(callers(), [Confidence::Proven]);
    let status = reader.graph.status(&View::Working).unwrap();
    assert!(status.current, "{status:?}");
    reader.write("src/run.rs", "pub fn odd() { more!().send(); }\n");
    assert!(!callers().contains(&Confidence::Proven));
}

#[test]
fn a_snapshot_that_is_not_the_commit_of_this_clone_is_refused_whole() {
    let publisher = post();
    let honest = publisher.commit();
    let sent = Sent::of(&publisher, &honest);
    let reader = clone_of(&publisher);
    sent.restored_in(&reader).unwrap();

    // The same commit with the files of another one, named as the server would name it.
    publisher.write("src/run.rs", "pub fn odd() { nothing(); }\n");
    let other = Sent::of(&publisher, &publisher.commit());
    let revision = Revision::parse(&honest).unwrap();
    let forged = Sent::named(other.manifest.clone(), revision, other.packs.clone());
    let refused = forged.restored_in(&reader).unwrap_err();
    let RestoreError::Untrusted(Distrust::Text(file)) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(file, path("src/run.rs"));

    // The catalogue names another snapshot than the one that came.
    let swapped = Sent {
        published: sent.published.clone(),
        ..other
    };
    let refused = swapped.restored_in(&reader).unwrap_err();
    assert!(
        matches!(refused, RestoreError::Untrusted(Distrust::Snapshot)),
        "{refused:?}"
    );

    // The one before still stands.
    let did = reader.graph.synchronise(&View::Working).unwrap().did;
    assert_eq!((did.parsed, did.from_base), (0, 3), "{did:?}");
}
