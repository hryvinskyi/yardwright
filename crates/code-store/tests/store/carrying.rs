//! Snapshots that are carried from one store to another as packs.

use std::collections::BTreeMap;
use std::io;

use yw_code_model::adapter::AdapterProgram;
use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::LocalId;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::{AdapterId, BuildId, Directory, Ecosystem};
use yw_code_model::packages::Package;
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::publication::{
    ArchiveError, Checked, FactsEnd, Fault, Manifest, PackKind, Refusal, SnapshotReads, SnapshotRef,
};
use yw_code_model::reader::{BindingSource, BindingTarget, GapScope, GraphReader, OutsideTarget};
use yw_code_store::{BoundPair, ObservedRun, Store, StoreError, ViewKey, ViewName};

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
    let mut asked = 0;
    let repeats = |kind, after: Option<&str>| {
        asked += 1;
        assert!(asked < 99, "it is asked for ever");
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

fn build(name: &str) -> BindingSource {
    BindingSource::Build {
        build: BuildId::parse(name).unwrap(),
        indexer: "indexer".into(),
        version: "1".into(),
        artifact: Digest::of(name.as_bytes()),
    }
}

/// A view of which every list is longer than a pack. All files have long paths, so that few rows are
/// enough. One reference leads everywhere, and one declaration was run by every test, so that packs end
/// in the middle of what is said of one and the same thing.
fn long_lists() -> Machine {
    let long = "directory/".repeat(90);
    let packages = (0..1400).map(|number| Package {
        name: format!("{number}{long}"),
        version: None,
        ecosystem: Ecosystem::cargo(),
        directory: Directory::root(),
        manifest: path("Cargo.toml"),
        roots: Vec::new(),
        dependencies: Vec::new(),
        features: BTreeMap::new(),
    });
    let mut checkout = Checkout {
        packages: packages.collect(),
        ..Checkout::default()
    };
    for file in 0..1300 {
        checkout.write(
            &format!("{long}f{file:04}.rs"),
            "fn send\nfn draw\ncall send\ncall draw",
        );
    }
    let machine = Machine::with(checkout);
    let names = machine.checkout.files.keys();
    let covered: Vec<_> = names.map(|file| machine.checkout.covered(file)).collect();
    let end = |file: usize, local| FactsEnd {
        path: covered[file].path.clone(),
        facts: covered[file].facts,
        local: LocalId(local),
    };
    let pair = |from, local, target| BoundPair {
        reference: end(from, local),
        target,
    };
    let here = |file| BindingTarget::Here(end(file, 0));
    // What stands before the reference of many targets in its file must not be sent once more.
    let mut pairs = vec![pair(1, 0, here(1))];
    pairs.extend((0..covered.len()).map(|to| pair(1, 1, here(to))));
    pairs.extend((2..covered.len()).map(|from| pair(from, 0, here(from))));
    pairs.push(pair(
        1,
        1,
        BindingTarget::Outside(OutsideTarget {
            ecosystem: Ecosystem::cargo(),
            package: "core".into(),
            module: None,
            name: "send".into(),
            versions: Vec::new(),
        }),
    ));
    let store = &machine.kept.store;
    for source in [build("linux"), build("macos")] {
        let bound = store.replace_bindings(&machine.key, &source, &revision('a'), &covered, &pairs);
        assert_eq!(usize::try_from(bound.unwrap().pairs).unwrap(), pairs.len());
    }
    let outside = BindingSource::Adapter {
        program: AdapterProgram::new(
            AdapterId::parse("asked").unwrap(),
            "1",
            Digest::of(b"program"),
        )
        .unwrap(),
        local: false,
    };
    store
        .replace_bindings(&machine.key, &outside, &revision('a'), &[], &[])
        .unwrap();
    for report in ["first", "second"] {
        let run = |local, test: usize| ObservedRun {
            target: end(1, local),
            test: Some(format!("test {test}")),
            result: TestResult::Passed,
        };
        let mut runs = vec![run(1, 0), run(0, 0)];
        runs.extend((1..1300).map(|test| run(1, test)));
        let report = Digest::of(report.as_bytes());
        store
            .replace_observations(&machine.key, &report, &revision('a'), &runs)
            .unwrap();
    }
    let interfaces: Vec<_> = (0..1400)
        .map(|number| InterfaceFact {
            side: Side::Provides,
            protocol: Protocol::Http,
            document: path("api.json"),
            title: long.clone(),
            version: None,
            operation: number.to_string(),
            method: None,
            route: None,
            handler: None,
            content: Digest::of(b"as it is"),
            site: Site {
                span: Span { start: 0, end: 4 },
                place: Place { line: 1, column: 1 },
            },
        })
        .collect();
    store.replace_interfaces(&machine.key, &interfaces).unwrap();
    machine
}

#[test]
fn a_list_that_is_longer_than_a_pack_arrives_whole_wherever_it_is_cut() {
    let machine = long_lists();
    // Their number is limited here, so that packs which do not go on end the test.
    let packs = machine.promised();
    let sent = machine.manifest();
    for (kind, rows) in [
        (PackKind::Files, 1300),
        (PackKind::Packages, 1400),
        (PackKind::Interfaces, 1400),
        // Of each build, six rows for its files, and one of the program that covers none.
        (PackKind::Witnesses, 13),
        (PackKind::Bindings, 2 * 2600),
        (PackKind::Observations, 2 * 1301),
    ] {
        let summary = sent.packs[&kind];
        assert!(summary.packs > 1, "{kind:?}: {summary:?}");
        assert_eq!(summary.rows, rows, "{kind:?}");
        let of_kind = packs.iter().filter(|pack| pack.kind() == kind);
        assert_eq!(of_kind.count(), usize::try_from(summary.packs).unwrap());
    }
    let archive = Archive::new();
    archive.publish(&main_branch(), &machine);
    let kept = Kept::new();
    assert_eq!(restore(&archive, &kept.store).unwrap(), Checked::Whole);

    let [before, after] = [(&machine.kept.store, &machine.key), (&kept.store, &base())]
        .map(|(store, key)| store.status(key).unwrap().unwrap());
    assert_eq!(after.inputs, before.inputs);
    assert_eq!(after.witnesses, before.witnesses);
    assert_eq!(after.reports, before.reports);
    // Every store sends them in one order.
    assert_eq!(kept.store.manifest(&base()).unwrap().packs, sent.packs);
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

/// For so long, in seconds, a snapshot that nobody goes on fetching stays.
const DAY: i64 = 24 * 60 * 60;

#[test]
fn a_view_that_is_on_its_way_is_not_pruned_until_a_day_is_over() {
    let archive = Archive::new();
    archive.publish(
        &main_branch(),
        &Machine::at('a', &[("src/a.rs", "fn send")]),
    );
    let snapshot = archive.named(&main_branch());
    let whole = manifest(&archive, &snapshot);
    for (age, stays) in [(0, true), (DAY - 60, true), (DAY, false)] {
        let kept = Kept::new();
        let other = kept.again();
        let mut pruned = Vec::new();
        let fetch = |kind, after: Option<&str>| {
            if kind == PackKind::Facts {
                if age > 0 {
                    let database = kept.database();
                    let earlier = "UPDATE views SET asked = asked - 1000 * ?1";
                    assert_eq!(database.execute(earlier, [age]).unwrap(), 1);
                }
                pruned.push(other.prune(&[]).unwrap().views);
            }
            archive.store.export(&snapshot, kind, after)
        };
        let ended = kept.store.restore(&base(), &whole, fetch);
        assert_eq!(pruned, [u64::from(!stays)], "after {age} seconds");
        assert_eq!(
            matches!(ended, Ok(Checked::Whole)),
            stays,
            "after {age} seconds: {ended:?}"
        );
    }
}
