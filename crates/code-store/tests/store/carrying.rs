//! Snapshots that are carried from one store to another as packs.

use std::io;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::BuildId;
use yw_code_model::publication::{
    ArchiveError, Checked, Fault, Manifest, PackKind, Refusal, SnapshotReads, SnapshotRef,
};
use yw_code_model::reader::{BindingSource, GapScope, GraphReader};
use yw_code_store::{Store, StoreError, ViewKey, ViewName};

use crate::reading::{Both, ask_everything, both};
use crate::support::{
    Archive, Checkout, Kept, Machine, Reading, main_branch, path, places, revision, view,
};

fn base() -> ViewKey {
    view("elsewhere", ViewName::Base(revision('a')))
}

fn manifest(archive: &Archive, snapshot: &SnapshotRef) -> Manifest {
    SnapshotReads::manifest(&archive.store, snapshot).unwrap()
}

/// Takes a published snapshot into another store.
fn restore(archive: &Archive, into: &Store) -> Result<Checked, ArchiveError> {
    let snapshot = archive.named(&main_branch());
    let export = |kind, after: Option<&str>| archive.store.export(&snapshot, kind, after);
    into.restore(&base(), &manifest(archive, &snapshot), export)
}

#[test]
fn a_view_that_was_published_and_restored_answers_as_before() {
    let Both {
        memory,
        kept,
        key,
        paths,
    } = both();
    let machine = Machine {
        kept,
        key,
        checkout: Checkout::default(),
    };
    let archive = Archive::new();
    archive.publish(&main_branch(), &machine);
    let kept = Kept::new();
    assert_eq!(restore(&archive, &kept.store).unwrap(), Checked::Whole);

    let status = kept.store.status(&base()).unwrap().unwrap();
    assert_eq!(status.inputs, machine.manifest().inputs);
    assert_eq!(status.version.snapshot, status.inputs.identity());
    ask_everything(&Both {
        memory,
        kept,
        key: base(),
        paths,
    });
}

#[test]
fn what_was_restored_is_taken_for_parsed_only_where_it_is_named_as_the_base() {
    let archive = Archive::new();
    let files = [("src/a.rs", "fn send"), ("src/b.rs", "call send")];
    archive.publish(&main_branch(), &Machine::at('a', &files));
    let kept = Kept::new();
    restore(&archive, &kept.store).unwrap();

    let checkout = Checkout::of(&files);
    let synchronise = |name, base: Option<&ViewKey>| {
        let key = view("elsewhere", name);
        let store = &kept.store;
        let report = store.synchronise(&key, base, &checkout, &Reading::default());
        let report = report.unwrap();
        (report.parsed, report.from_base)
    };
    assert_eq!(synchronise(ViewName::Working, Some(&base())), (0, 2));
    assert_eq!(synchronise(ViewName::Staged, None), (2, 0));
}

#[test]
fn lists_and_facts_that_are_longer_than_a_pack_arrive_whole() {
    let mut checkout = Checkout {
        gaps: (0..5000)
            .map(|gap| Gap {
                detail: Some(format!("{gap:0400}")),
                ..Gap::new(GapReason::AdapterMissing)
            })
            .collect(),
        ..Checkout::default()
    };
    let large: String = (0..2600).map(|line| format!("fn name_{line}\n")).collect();
    checkout.write("src/large.rs", &large);
    for file in 0..300 {
        checkout.write(&format!("src/f{file:03}.rs"), "call name_7");
    }
    let machine = Machine::with(checkout);
    let checkout = &machine.checkout;
    let covered: Vec<_> = checkout
        .files
        .keys()
        .map(|file| checkout.covered(file))
        .collect();
    let source = BindingSource::Build {
        build: BuildId::parse("linux").unwrap(),
        indexer: "indexer".into(),
        version: "1".into(),
        artifact: checkout.digest("src/large.rs"),
    };
    let store = &machine.kept.store;
    store
        .replace_bindings(&machine.key, &source, &revision('a'), &covered, &[])
        .unwrap();
    assert!(machine.packs(PackKind::Gaps).len() > 1);
    assert!(machine.packs(PackKind::Facts).len() > 1);
    let archive = Archive::new();
    archive.publish(&main_branch(), &machine);
    let kept = Kept::new();
    // Somebody who sends the first pack for ever is not listened to for ever.
    let snapshot = archive.named(&main_branch());
    let repeats = |kind, after: Option<&str>| {
        let after = after.filter(|_| kind != PackKind::Facts);
        archive.store.export(&snapshot, kind, after)
    };
    let ended = kept
        .store
        .restore(&base(), &manifest(&archive, &snapshot), repeats);
    assert!(matches!(ended, Ok(Checked::Refused { .. })), "{ended:?}");
    assert_eq!(restore(&archive, &kept.store).unwrap(), Checked::Whole);

    let [before, after] = [(store, &machine.key), (&kept.store, &base())]
        .map(|(store, key)| store.reader(key).unwrap());
    assert_eq!(after.coverage().unwrap(), before.coverage().unwrap());
    let gaps = |reader: &dyn GraphReader| reader.gaps(GapScope::Everything, 9999).unwrap();
    assert!(gaps(&after) == gaps(&before), "the gaps are others");
    assert_eq!(places(&after, "name_2599"), ["src/large.rs#name_2599"]);
}

#[test]
fn a_view_that_does_not_arrive_whole_leaves_the_one_before() {
    let archive = Archive::new();
    archive.publish(&main_branch(), &Machine::at('a', &[("src/a.rs", "fn old")]));
    let kept = Kept::new();
    restore(&archive, &kept.store).unwrap();
    archive.publish(&main_branch(), &Machine::at('b', &[("src/a.rs", "fn new")]));
    let snapshot = archive.named(&main_branch());
    let whole = manifest(&archive, &snapshot);
    let export = |kind, after: Option<&str>| archive.store.export(&snapshot, kind, after);

    let ends = |kind, after: Option<&str>| match kind {
        PackKind::Facts => Ok(None),
        _ => export(kind, after),
    };
    let ended = kept.store.restore(&base(), &whole, ends).unwrap();
    let Checked::Refused { reason, faults } = ended else {
        panic!("{ended:?}")
    };
    assert_eq!(reason, Refusal::Incomplete);
    assert!(
        matches!(&faults.first[..], [Fault::Facts { path: of, .. }] if *of == path("src/a.rs")),
        "{faults:?}"
    );
    let breaks = |kind, after: Option<&str>| match kind {
        PackKind::Facts => Err(io::Error::other("the connection ended")),
        _ => export(kind, after).map_err(io::Error::other),
    };
    let broken = kept.store.restore(&base(), &whole, breaks);
    assert!(
        matches!(broken, Err(ArchiveError::Unavailable(_))),
        "{broken:?}"
    );
    let mut asked = 0;
    let mixes = |kind, after: Option<&str>| {
        asked += 1;
        assert!(asked < 99, "it is asked for ever");
        match kind {
            PackKind::Facts => export(PackKind::Files, None),
            _ => export(kind, after),
        }
    };
    let mixed = kept.store.restore(&base(), &whole, mixes);
    let kind = PackKind::Files;
    assert!(
        matches!(&mixed, Err(ArchiveError::NotAnnounced { kind: of, .. }) if *of == kind),
        "{mixed:?}"
    );
    let reader = kept.store.reader(&base()).unwrap();
    assert_eq!(places(&reader, "old"), ["src/a.rs#old"]);
    assert_eq!(kept.store.prune(&[base()]).unwrap().views, 0);
    let absent = view("elsewhere", ViewName::Staged);
    let none = kept.store.manifest(&absent);
    assert!(matches!(none, Err(StoreError::NoView)), "{none:?}");
}
