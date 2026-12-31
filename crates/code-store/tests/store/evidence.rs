//! What builds and reports say, and what becomes of it when the files change.

use std::collections::BTreeMap;

use yw_code_model::adapter::AdapterProgram;
use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::LocalId;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{AdapterId, BuildId, Directory, Ecosystem, Language};
use yw_code_model::packages::Package;
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::{
    BindingSource, BindingTarget, GraphReader, OutsideTarget, ReferenceId,
};
use yw_code_store::{
    BoundPair, CoveredFile, ObservedRun, Reanalysis, Reason, Report, SeenFiles, StoreError, Witness,
};

use crate::support::{Checkout, Kept, Reading, only, path, revision, working};

pub fn build(name: &str, artifact: &str) -> BindingSource {
    BindingSource::Build {
        build: BuildId::parse(name).unwrap(),
        indexer: "indexer".into(),
        version: "1".into(),
        artifact: Digest::of(artifact.as_bytes()),
    }
}

fn checkout() -> Checkout {
    Checkout::of(&[("src/a.rs", "fn send\nfn carry"), ("src/b.rs", "call send")])
}

/// The call in `src/b.rs` bound to a declaration of `src/a.rs`.
fn pair(checkout: &Checkout, target: u32) -> BoundPair {
    BoundPair {
        reference: FactsEnd {
            path: path("src/b.rs"),
            facts: checkout.digest("src/b.rs"),
            local: LocalId(0),
        },
        target: BindingTarget::Here(end(checkout, target)),
    }
}

fn end(checkout: &Checkout, target: u32) -> FactsEnd {
    FactsEnd {
        path: path("src/a.rs"),
        facts: checkout.digest("src/a.rs"),
        local: LocalId(target),
    }
}

/// The names of the builds that bind the call, each with the declaration they name.
fn bound(kept: &Kept) -> Vec<(String, u32)> {
    let reader = kept.store.reader(&working()).unwrap();
    let file = reader.file(&path("src/b.rs")).unwrap().unwrap().file.id;
    let call = ReferenceId {
        file,
        local: LocalId(0),
    };
    let rows = reader.bindings_from(call).unwrap();
    rows.into_iter()
        .map(|binding| {
            let BindingTarget::Here(target) = binding.target else {
                panic!("no pair leads outside here")
            };
            match binding.source {
                BindingSource::Build { build, .. } => (build.to_string(), target.local.0),
                BindingSource::Adapter { program, .. } => {
                    (program.id().to_string(), target.local.0)
                }
            }
        })
        .collect()
}

#[test]
fn an_artifact_replaces_the_earlier_one_of_its_build_and_stands_beside_those_of_others() {
    let kept = Kept::new();
    let checkout = checkout();
    let replace = |source: &BindingSource, pairs: &[BoundPair]| {
        kept.store
            .replace_bindings(&working(), source, &revision('a'), &[], pairs)
    };
    assert!(matches!(
        replace(&build("linux", "1"), &[]),
        Err(StoreError::NoView)
    ));
    kept.store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    let artifacts = || {
        let status = kept.store.status(&working()).unwrap().unwrap();
        assert_eq!(status.version.snapshot, status.inputs.identity());
        status.inputs.artifacts.into_values().collect::<Vec<_>>()
    };

    replace(&build("linux", "1"), &[pair(&checkout, 0)]).unwrap();
    replace(&build("macos", "2"), &[pair(&checkout, 0)]).unwrap();
    assert_eq!(bound(&kept), [("linux".into(), 0), ("macos".into(), 0)]);

    replace(&build("linux", "3"), &[pair(&checkout, 1)]).unwrap();
    assert_eq!(bound(&kept), [("linux".into(), 1), ("macos".into(), 0)]);
    assert_eq!(artifacts(), [Digest::of(b"3"), Digest::of(b"2")]);

    replace(&build("linux", "4"), &[]).unwrap();
    assert_eq!(bound(&kept), [("macos".into(), 0)]);
}

#[test]
fn a_binding_holds_only_while_both_its_files_are_what_the_build_saw() {
    let kept = Kept::new();
    let mut now = checkout();
    let synchronise = |checkout: &Checkout| {
        kept.store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap()
    };
    synchronise(&now);
    let pairs = [pair(&now, 0)];
    let replace = || {
        let linux = build("linux", "1");
        let bound = kept
            .store
            .replace_bindings(&working(), &linux, &revision('a'), &[], &pairs);
        bound.unwrap().pairs
    };
    assert_eq!(replace(), 1);

    for file in ["src/a.rs", "src/b.rs"] {
        let text = now.files[file].clone();
        now.write(file, &format!("fn other\n{text}"));
        let report = synchronise(&now);
        assert!(
            report.reanalysed.contains(&Reanalysis {
                reason: Reason::Evidence,
                files: 0
            }),
            "{file}: {report:?}"
        );
        assert_eq!(bound(&kept), [], "{file} is another one");
        assert_eq!(replace(), 0);
        now.write(file, &text);
        synchronise(&now);
        assert_eq!(bound(&kept), [("linux".into(), 0)], "{file} came back");
    }
}

#[test]
fn a_file_is_semantic_while_it_is_as_a_build_covered_it_whether_or_not_a_pair_lies_in_it() {
    let kept = Kept::new();
    let mut now = checkout();
    let synchronise = |checkout: &Checkout| {
        kept.store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap();
    };
    synchronise(&now);
    let pairs = [pair(&now, 0)];
    let semantic = || {
        let reader = kept.store.reader(&working()).unwrap();
        reader.coverage().unwrap().languages[&Language::rust()].semantic
    };
    let cover = |build: &BindingSource, covered: &[CoveredFile]| {
        kept.store
            .replace_bindings(&working(), build, &revision('a'), covered, &pairs)
            .unwrap();
    };
    cover(&build("linux", "1"), &[]);
    assert_eq!(semantic(), 0, "a pair alone does not cover its file");
    let both = ["src/a.rs", "src/b.rs"].map(|file| now.covered(file));
    cover(&build("linux", "2"), &both);
    cover(&build("macos", "3"), &both[1..]);
    assert_eq!(semantic(), 2);

    let text = now.files["src/a.rs"].clone();
    now.write("src/a.rs", "fn other");
    synchronise(&now);
    assert_eq!(semantic(), 1, "only the other file is what it was");
    now.write("src/a.rs", &text);
    synchronise(&now);
    assert_eq!(semantic(), 2);
}

#[test]
fn files_that_the_next_artifact_of_a_build_leaves_out_are_told_until_the_one_after_it() {
    let kept = Kept::new();
    let mut checkout = Checkout::of(&[
        ("src/a.rs", "fn send"),
        ("src/b.rs", "fn carry"),
        ("src/c.rs", "fn draw"),
        ("src/d.rs", "fn open"),
    ]);
    let synchronise = |checkout: &Checkout| {
        kept.store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap();
    };
    synchronise(&checkout);
    let all = ["src/a.rs", "src/b.rs", "src/c.rs"].map(|file| checkout.covered(file));
    let cover = |source: &BindingSource, covered: &[CoveredFile]| {
        let bound = kept
            .store
            .replace_bindings(&working(), source, &revision('a'), covered, &[]);
        bound.unwrap().lost
    };
    let program = |version: &str| BindingSource::Adapter {
        program: AdapterProgram::new(
            AdapterId::parse("server").unwrap(),
            version,
            Digest::of(b"program"),
        )
        .unwrap(),
        local: false,
    };
    assert_eq!(cover(&build("linux", "1"), &all), []);
    assert_eq!(cover(&build("macos", "1"), &all), []);
    assert_eq!(cover(&program("1"), &all), []);
    assert_eq!(cover(&program("2"), &[]), [], "only a build has artifacts");

    // What it covers with other facts than the view has is covered all the same.
    let other = CoveredFile {
        facts: Digest::of(b"others"),
        ..all[0].clone()
    };
    let lost = [path("src/b.rs"), path("src/c.rs")];
    for time in ["first", "once more"] {
        let found = cover(&build("linux", "2"), std::slice::from_ref(&other));
        assert_eq!(found, lost, "the same artifact, {time}");
    }
    let told = || {
        let status = kept.store.status(&working()).unwrap().unwrap();
        let lost = |witness: Witness| (!witness.lost.is_empty()).then_some(witness);
        let mut losing = status.witnesses.into_iter().filter_map(lost);
        let witness = losing.next().unwrap();
        assert_eq!(losing.next(), None);
        assert_eq!(witness.source, build("linux", "2"));
        witness.lost
    };
    assert_eq!(told(), lost);

    checkout.remove("src/b.rs");
    synchronise(&checkout);
    assert_eq!(told(), lost[1..], "the view has no such file");

    assert_eq!(cover(&build("linux", "3"), &[]), [path("src/a.rs")]);
    assert_eq!(cover(&build("linux", "4"), &[]), []);
}

#[test]
fn the_status_says_who_spoke_of_the_view_and_how_much_of_it_holds() {
    let kept = Kept::new();
    let mut now = checkout();
    let synchronise = |checkout: &Checkout| {
        kept.store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap();
        let status = kept.store.status(&working()).unwrap().unwrap();
        (status.witnesses, status.reports)
    };
    assert_eq!(synchronise(&now), (Vec::new(), Vec::new()));
    let source = build("linux", "1");
    let covered = ["src/a.rs", "src/b.rs"].map(|file| now.covered(file));
    let outside = BoundPair {
        target: BindingTarget::Outside(OutsideTarget {
            ecosystem: Ecosystem::cargo(),
            package: "mail".into(),
            module: None,
            name: "push".into(),
            versions: Vec::new(),
        }),
        ..pair(&now, 0)
    };
    let pairs = [pair(&now, 0), pair(&now, 1), outside];
    let bound = kept
        .store
        .replace_bindings(&working(), &source, &revision('b'), &covered, &pairs)
        .unwrap();
    assert_eq!(bound.pairs, 3);
    let report = Digest::of(b"report");
    let run = |target| ObservedRun {
        target,
        test: None,
        result: TestResult::Passed,
    };
    let call = FactsEnd {
        path: path("src/b.rs"),
        facts: now.digest("src/b.rs"),
        local: LocalId(0),
    };
    let runs = [run(end(&now, 0)), run(end(&now, 1)), run(call)];
    kept.store
        .replace_observations(&working(), &report, &revision('c'), &runs)
        .unwrap();
    let told = |files: u64, pairs: u64, seen: u64, runs: u64| {
        let witness = Witness {
            source: source.clone(),
            revision: revision('b'),
            files,
            pairs,
            lost: Vec::new(),
        };
        let report = Report {
            digest: report,
            revision: revision('c'),
            files: seen,
            runs,
        };
        (vec![witness], vec![report])
    };
    assert_eq!(synchronise(&now), told(2, 3, 2, 3));
    now.write("src/a.rs", "fn other");
    assert_eq!(synchronise(&now), told(1, 1, 1, 1), "one leads outside");
    now.write("src/b.rs", "fn other");
    assert_eq!(synchronise(&now), told(0, 0, 0, 0));
}

#[test]
fn a_report_is_replaced_by_itself_and_what_it_saw_goes_with_the_file() {
    let kept = Kept::new();
    let mut checkout = checkout();
    kept.store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    let observe = |report: &str, tests: &[&str]| {
        let runs: Vec<ObservedRun> = tests
            .iter()
            .map(|test| ObservedRun {
                target: end(&self::checkout(), 0),
                test: Some((*test).to_owned()),
                result: TestResult::Passed,
            })
            .collect();
        kept.store
            .replace_observations(
                &working(),
                &Digest::of(report.as_bytes()),
                &revision('a'),
                &runs,
            )
            .unwrap()
    };
    let seen = || {
        let reader = kept.store.reader(&working()).unwrap();
        let rows = reader.observations(only(&reader, "send"), 9).unwrap();
        rows.into_iter()
            .map(|row| row.test.unwrap())
            .collect::<Vec<_>>()
    };
    observe("one", &["fast", "slow"]);
    observe("two", &["other"]);
    // The reports stand in the order of their digests, and the runs of one as it gives them.
    assert_eq!(seen(), ["other", "fast", "slow"]);
    observe("one", &["fast"]);
    assert_eq!(seen(), ["other", "fast"]);

    checkout.write("src/a.rs", "fn new\nfn send\nfn carry");
    kept.store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    assert_eq!(seen(), [""; 0]);
}

fn program(id: &str, version: &str, local: bool) -> BindingSource {
    BindingSource::Adapter {
        program: AdapterProgram::new(
            AdapterId::parse(id).unwrap(),
            version,
            Digest::of(b"program"),
        )
        .unwrap(),
        local,
    }
}

/// Two calls, and what a program says of either.
fn two_calls() -> (Checkout, [BoundPair; 2]) {
    let checkout = Checkout::of(&[
        ("src/a.rs", "fn send\nfn carry"),
        ("src/b.rs", "call send\ncall carry"),
    ]);
    let first = pair(&checkout, 0);
    let mut second = pair(&checkout, 1);
    second.reference.local = LocalId(1);
    (checkout, [first, second])
}

fn seen(kept: &Kept) -> Digest {
    let reader = kept.store.reader(&working()).unwrap();
    reader.version().snapshot
}

/// The state that a program is asked about now, as its word names it afterwards.
fn asked_about(kept: &Kept) -> SeenFiles {
    let reader = kept.store.reader(&working()).unwrap();
    reader.seen_files().unwrap()
}

/// How many pairs each of those who spoke of the view has there.
fn pairs(kept: &Kept) -> Vec<u64> {
    let status = kept.store.status(&working()).unwrap().unwrap();
    status.witnesses.iter().map(|one| one.pairs).collect()
}

#[test]
fn what_a_program_says_of_a_few_places_is_joined_and_covers_no_file() {
    let kept = Kept::new();
    let (mut checkout, [first, second]) = two_calls();
    let synchronise = |checkout: &Checkout| {
        kept.store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap();
    };
    synchronise(&checkout);
    let add = |asked: &SeenFiles, version: &str, pair: &BoundPair| {
        let words = [(program("server", version, false), vec![pair.clone()])];
        let store = &kept.store;
        store.add_bindings(&working(), asked, &revision('a'), &words)
    };
    let (asked, before) = (asked_about(&kept), seen(&kept));
    add(&asked, "1", &first).unwrap();
    assert_ne!(seen(&kept), before, "an answer is of what is known");
    // Somebody else asked at the same time, before the first word was known.
    add(&asked, "1", &second).unwrap();
    assert_eq!(pairs(&kept), [2]);
    let reader = kept.store.reader(&working()).unwrap();
    let coverage = reader.coverage().unwrap();
    assert_eq!(coverage.languages[&Language::rust()].semantic, 0);
    drop(reader);

    let BindingSource::Adapter {
        program: before,
        local,
    } = program("server", "1", false)
    else {
        panic!("it is a program");
    };
    let started_otherwise =
        AdapterProgram::new(before.id().clone(), "1", Digest::of(b"other arguments")).unwrap();
    let otherwise = BindingSource::Adapter {
        program: started_otherwise,
        local,
    };
    let words = [(otherwise, vec![first.clone()])];
    let store = &kept.store;
    store
        .add_bindings(&working(), &asked_about(&kept), &revision('a'), &words)
        .unwrap();
    assert_eq!(pairs(&kept), [1], "started otherwise it says it anew");

    add(&asked_about(&kept), "2", &first).unwrap();
    assert_eq!(pairs(&kept), [1], "another version says it anew");

    // The program was asked about what is not kept any more.
    let asked = asked_about(&kept);
    checkout.commit = Some('b');
    synchronise(&checkout);
    let of_other_commit = add(&asked, "2", &second);
    assert!(
        matches!(of_other_commit, Err(StoreError::Moved)),
        "{of_other_commit:?}"
    );
    let asked = asked_about(&kept);
    checkout.write("src/c.rs", "fn other");
    synchronise(&checkout);
    let of_other_files = add(&asked, "2", &second);
    assert!(
        matches!(of_other_files, Err(StoreError::Moved)),
        "{of_other_files:?}"
    );
    // A program reads the manifests too, and these are no files of the view.
    let asked = asked_about(&kept);
    checkout.packages = vec![Package {
        name: "widgets".into(),
        version: None,
        ecosystem: Ecosystem::cargo(),
        directory: Directory::root(),
        manifest: path("Cargo.toml"),
        roots: Vec::new(),
        dependencies: Vec::new(),
        features: BTreeMap::new(),
    }];
    synchronise(&checkout);
    let of_other_packages = add(&asked, "2", &second);
    assert!(
        matches!(of_other_packages, Err(StoreError::Moved)),
        "{of_other_packages:?}"
    );
    assert_eq!(pairs(&kept), [1]);
}

#[test]
fn what_was_said_of_local_files_is_gone_with_the_first_change_of_any_file() {
    let kept = Kept::new();
    let (mut now, [first, _]) = two_calls();
    let synchronise = |checkout: &Checkout| {
        kept.store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap()
    };
    synchronise(&now);
    let words = [
        (program("of-a-commit", "1", false), vec![first.clone()]),
        (program("of-the-disk", "1", true), vec![first]),
    ];
    let store = &kept.store;
    store
        .add_bindings(&working(), &asked_about(&kept), &revision('a'), &words)
        .unwrap();
    let who = || bound(&kept).into_iter().map(|(name, _)| name);
    synchronise(&now);
    assert_eq!(who().count(), 2, "nothing changed");

    now.write("src/c.rs", "fn other");
    synchronise(&now);
    assert_eq!(who().collect::<Vec<_>>(), ["of-a-commit"]);
    now.remove("src/c.rs");
    synchronise(&now);
    assert_eq!(who().count(), 1, "it does not come back");
}

#[test]
fn a_program_that_gave_facts_is_known_to_the_view_and_to_its_snapshot() {
    let kept = Kept::new();
    let id = AdapterId::parse("reader").unwrap();
    let made_by = AdapterProgram::new(id.clone(), "2.0", Digest::of(b"program")).unwrap();
    let reading = Reading {
        rust: Box::leak(made_by.grammar().0.into_boxed_str()),
        ..Reading::default()
    };
    kept.store
        .synchronise(&working(), None, &checkout(), &reading)
        .unwrap();
    let reader = kept.store.reader(&working()).unwrap();
    let programs = reader.programs().unwrap();
    assert_eq!(programs.get(&Language::rust()), Some(&made_by));
    let status = kept.store.status(&working()).unwrap().unwrap();
    assert_eq!(
        status.inputs.adapters.get(&id).map(String::as_str),
        Some("2.0")
    );
    assert_eq!(status.version.snapshot, status.inputs.identity());
}

/// A run of `send` in `src/a.rs` by a test.
fn run(checkout: &Checkout, test: &str) -> ObservedRun {
    ObservedRun {
        target: end(checkout, 0),
        test: Some(test.to_owned()),
        result: TestResult::Passed,
    }
}

#[test]
fn whatever_is_said_of_a_view_and_changes_an_answer_changes_its_snapshot() {
    let kept = Kept::new();
    let store = &kept.store;
    let (mut checkout, [first, second]) = two_calls();
    let synchronise = |checkout: &Checkout| {
        store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap();
    };
    synchronise(&checkout);
    let ask = |pair: &BoundPair| {
        let words = [(program("server", "1", false), vec![pair.clone()])];
        store
            .add_bindings(&working(), &asked_about(&kept), &revision('a'), &words)
            .unwrap();
    };
    let observe = |digit: char, tests: &[&str]| {
        let runs: Vec<_> = tests.iter().map(|test| run(&two_calls().0, test)).collect();
        let report = Digest::of(b"report");
        store
            .replace_observations(&working(), &report, &revision(digit), &runs)
            .unwrap();
    };
    let cover = |digit: char, covered: &[CoveredFile]| {
        let linux = build("linux", "1");
        store
            .replace_bindings(&working(), &linux, &revision(digit), covered, &[])
            .unwrap();
    };
    let covered = checkout.covered("src/a.rs");
    let mut snapshots = vec![seen(&kept)];
    let mut same = Vec::new();
    let mut look = |what: &'static str| {
        let now = seen(&kept);
        if snapshots.contains(&now) {
            same.push(what);
        }
        snapshots.push(now);
    };

    ask(&first);
    look("the first word of a program");
    ask(&second);
    look("another word of the same program");
    cover('a', &[]);
    look("a build");
    cover('a', std::slice::from_ref(&covered));
    look("a file that the build covers");
    cover('b', &[covered]);
    look("the revision that was built");
    observe('a', &["fast"]);
    look("a report");
    observe('a', &["fast", "slow"]);
    look("a run of the report");
    observe('b', &["fast", "slow"]);
    look("the revision that was run");
    checkout.gaps = vec![Gap::new(GapReason::AdapterMissing)];
    synchronise(&checkout);
    look("a gap that is of no file");
    checkout.unread = 1;
    synchronise(&checkout);
    look("a file that is not read");

    assert_eq!(same, [""; 0], "the snapshot is one that was there before");
}

#[test]
fn views_that_hold_the_same_have_one_snapshot_and_answer_alike_however_they_came_to_it() {
    let checkout = checkout();
    let elsewhere = Digest::of(b"other facts");
    let told = |names: [&str; 2], is_detour: bool| {
        let kept = Kept::new();
        kept.store
            .synchronise(&working(), None, &checkout, &Reading::default())
            .unwrap();
        let bind = |name: &str, pairs: &[BoundPair]| {
            kept.store
                .replace_bindings(&working(), &build(name, name), &revision('a'), &[], pairs)
                .unwrap();
        };
        let observe = |name: &str, runs: &[ObservedRun]| {
            let report = Digest::of(name.as_bytes());
            kept.store
                .replace_observations(&working(), &report, &revision('a'), runs)
                .unwrap();
        };
        for name in names {
            let mut pairs = vec![pair(&checkout, 0)];
            let mut runs = vec![run(&checkout, name)];
            if is_detour {
                bind(name, &[pair(&checkout, 1)]);
                observe(name, &[run(&checkout, "earlier")]);
                // What is said of other facts than the view has does not hold in it.
                let mut other = pair(&checkout, 1);
                other.reference.facts = elsewhere;
                pairs.push(other);
                let mut other = run(&checkout, "of other facts");
                other.target.facts = elsewhere;
                runs.push(other);
            }
            bind(name, &pairs);
            observe(name, &runs);
        }
        let reader = kept.store.reader(&working()).unwrap();
        let runs = reader.observations(only(&reader, "send"), 9).unwrap();
        let tests: Vec<_> = runs.into_iter().map(|run| run.test.unwrap()).collect();
        (seen(&kept), bound(&kept), tests)
    };
    assert_eq!(
        told(["linux", "macos"], false),
        told(["macos", "linux"], true)
    );
}
