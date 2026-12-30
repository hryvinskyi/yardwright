//! What builds say beside what the code states.

use yw_code_model::evidence::{Confidence, Evidence};
use yw_code_model::facts::{DeclarationKind, NameGround, NamePath, ReferenceRole, Target};
use yw_code_model::fakes::leads_to;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::BuildId;

use super::support::{Graph, Repository, build, imported, told, tree};

const TEXT: &str = "fn linux() {} fn macos() {} fn ask() { send() }";

/// A call of `send` that the code leads to this path, and what builds say: each its name, its index
/// and the function it names.
fn world(stated: NamePath, words: &[(&str, &str, &str)]) -> Graph {
    let graph = Repository::default()
        .file("src/a.rs", "src::a", TEXT, |file| {
            file.declare(DeclarationKind::Function, "fn linux() {}", "linux");
            file.declare(DeclarationKind::Function, "fn macos() {}", "macos");
            file.declare(DeclarationKind::Function, "fn ask() { send() }", "ask");
            file.refer(
                ReferenceRole::Call,
                "{ send() }",
                "send",
                Target::Path(stated),
            );
        })
        .graph();
    let reference = graph.reference("src/a.rs", "{ send() }", "send");
    let bindings = words
        .iter()
        .map(|(name, index, target)| {
            build(
                name,
                index,
                reference,
                graph.symbol(&format!("src/a.rs#{target}()")),
            )
        })
        .collect();
    graph.bound(bindings)
}

fn nowhere() -> NamePath {
    imported(tree("src::gone"), "send")
}

fn linux() -> NamePath {
    leads_to(tree("src::a"), "linux", NameGround::SameFile)
}

fn builds(evidence: &[Evidence]) -> Vec<BuildId> {
    evidence
        .iter()
        .filter_map(|one| match one {
            Evidence::Build { build, .. } => Some(build.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn two_builds_that_name_different_targets_prove_none_and_both_are_shown() {
    let graph = world(
        nowhere(),
        &[("on linux", "1", "linux"), ("on macos", "2", "macos")],
    );
    let resolution = graph.resolution("src/a.rs", "{ send() }", "send");
    let shown: Vec<(String, Confidence, Vec<BuildId>)> = resolution
        .targets
        .iter()
        .map(|target| {
            (
                graph.label(target.symbol),
                target.confidence,
                builds(&target.evidence),
            )
        })
        .collect();
    let id = |name| vec![BuildId::parse(name).unwrap()];
    assert_eq!(
        shown,
        [
            (
                "src/a.rs#linux()".to_owned(),
                Confidence::Possible,
                id("on linux")
            ),
            (
                "src/a.rs#macos()".to_owned(),
                Confidence::Possible,
                id("on macos")
            ),
        ]
    );
    assert!(
        resolution
            .gaps
            .iter()
            .any(|gap| gap.reason == GapReason::ConflictingEvidence)
    );
}

#[test]
fn the_word_of_the_builds_proves_a_target_unless_the_code_or_another_build_says_otherwise() {
    let proven = told(&["proven src/a.rs#linux()"], &[]);
    let both = told(
        &["possible src/a.rs#linux()", "possible src/a.rs#macos()"],
        &[GapReason::ConflictingEvidence],
    );
    let (one, other) = (("one", "1", "linux"), ("other", "2", "linux"));
    for (stated, words, expected) in [
        (nowhere(), vec![one], &proven),
        (nowhere(), vec![one, other], &proven),
        (linux(), vec![one], &proven),
        (linux(), vec![("one", "1", "macos")], &both),
        (nowhere(), vec![one, ("one", "1", "macos")], &both),
    ] {
        let graph = world(stated, &words);
        assert_eq!(
            &graph.told("src/a.rs", "{ send() }", "send"),
            expected,
            "{words:?}"
        );
    }
}

#[test]
fn builds_that_share_one_index_are_one_witness() {
    let graph = world(
        nowhere(),
        &[
            ("one", "1", "linux"),
            ("other", "1", "linux"),
            ("third", "2", "linux"),
        ],
    );
    let resolution = graph.resolution("src/a.rs", "{ send() }", "send");
    assert_eq!(resolution.targets[0].evidence.len(), 2);
}
