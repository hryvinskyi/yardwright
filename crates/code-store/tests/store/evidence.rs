//! What builds and reports say, and what becomes of it when the files change.

use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::LocalId;
use yw_code_model::names::{AdapterId, BuildId, Ecosystem, Language};
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::{
    BindingSource, BindingTarget, GraphReader, OutsideTarget, ReferenceId,
};
use yw_code_store::{
    BoundPair, CoveredFile, ObservedRun, Reanalysis, Reason, Report, StoreError, Witness,
};

use crate::support::{Checkout, Kept, Reading, only, path, revision, working};

fn build(name: &str, artifact: &str) -> BindingSource {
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
                BindingSource::Adapter { id, .. } => (id.to_string(), target.local.0),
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
        id: AdapterId::parse("server").unwrap(),
        version: version.into(),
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
    assert_eq!(seen(), ["fast", "slow", "other"]);
    observe("one", &["fast"]);
    assert_eq!(seen(), ["fast", "other"]);

    checkout.write("src/a.rs", "fn new\nfn send\nfn carry");
    kept.store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    assert_eq!(seen(), [""; 0]);
}
