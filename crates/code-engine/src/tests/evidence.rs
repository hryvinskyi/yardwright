//! What builds say beside what the code states.

use std::slice::from_ref;

use yw_code_model::adapter::AdapterProgram;
use yw_code_model::answer::Found;
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, Step, StepKind};
use yw_code_model::facts::{
    DeclarationKind, FileModule, GrammarVersion, LocalId, NameGround, NamePath, ReferenceRole,
    Target,
};
use yw_code_model::fakes::{FactsBuilder, MemoryGraph, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{AdapterId, BuildId, Language};
use yw_code_model::reader::{GraphReader, OutsideTarget, SymbolId};
use yw_code_model::terms::Origin;

use crate::Engine;

use super::support::{
    Endless, Graph, Repository, build, build_outside, candidate, far_send, imported, null, one_of,
    path, told, tree, under,
};

const TEXT: &str = "fn linux() {} fn macos() {} fn ask() { send() }";

/// A call of `send` that the code leads to this path, and what builds say: each its name, its index
/// and the function it names.
fn world(stated: NamePath, words: &[(&str, &str, &str)]) -> Graph {
    let graph = Repository::default()
        .file("src/a.rs", "src::a", TEXT, |file| {
            file.declare(DeclarationKind::Function, "fn linux() {}", "linux")
                .result = null();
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

/// The same world, where these builds lead the call into packages that are not here.
fn world_outside(stated: NamePath, here: &[(&str, &str, &str)], far: &[OutsideTarget]) -> Graph {
    let graph = world(stated, &[]);
    let reference = graph.reference("src/a.rs", "{ send() }", "send");
    let mut bindings: Vec<_> = here
        .iter()
        .map(|(name, index, target)| {
            let target = graph.symbol(&format!("src/a.rs#{target}()"));
            build(name, index, reference, target)
        })
        .collect();
    bindings.extend(far.iter().map(|target| {
        let index = format!("{} {:?}", target.package, target.versions);
        build_outside("far", &index, reference, target.clone())
    }));
    graph.bound(bindings)
}

/// Something that the text alone can only guess.
/// The function where the text says that it is there under a condition only.
fn perhaps(name: &str) -> NamePath {
    let mut one = candidate(tree("src::a"), name, NameGround::Ambient, 0);
    one.conditions = under(&["unix"]);
    one_of(vec![one])
}

#[test]
fn a_name_that_every_build_leads_outside_means_nothing_here_and_leaves_nothing_open() {
    let one = far_send("wire", "1.0.0");
    let both_versions = OutsideTarget {
        versions: vec!["1.0.0".to_owned(), "2.0.0".to_owned()],
        ..one.clone()
    };
    let newer = far_send("wire", "2.0.0");
    for (what, stated, far, expected) in [
        (
            "the text guesses",
            perhaps("linux"),
            vec![one.clone()],
            &one,
        ),
        ("the text knows nothing", nowhere(), vec![one.clone()], &one),
        (
            "two versions of one package",
            perhaps("linux"),
            vec![newer, one.clone()],
            &both_versions,
        ),
    ] {
        let graph = world_outside(stated, &[], &far);
        let resolution = graph.resolution("src/a.rs", "{ send() }", "send");
        assert_eq!(graph.words(&resolution), told(&[], &[]), "{what}");
        assert_eq!(resolution.outside, from_ref(expected), "{what}");
    }
}

#[test]
fn a_name_that_leads_outside_for_one_and_elsewhere_for_another_is_proven_by_neither() {
    let (wire, mail) = (far_send("wire", "1.0.0"), far_send("mail", "1.0.0"));
    let conflict = [GapReason::ConflictingEvidence];
    let linux_or_far = told(&["possible src/a.rs#linux()"], &conflict);
    let here = [("one", "1", "linux")];
    for (what, stated, here, far, expected) in [
        (
            "two builds",
            nowhere(),
            &here[..],
            vec![wire.clone()],
            &linux_or_far,
        ),
        (
            "a build and the text",
            linux(),
            &[],
            vec![wire.clone()],
            &linux_or_far,
        ),
        (
            "two packages",
            nowhere(),
            &[],
            vec![mail, wire],
            &told(&[], &conflict),
        ),
    ] {
        let graph = world_outside(stated, here, &far);
        let resolution = graph.resolution("src/a.rs", "{ send() }", "send");
        assert_eq!(&graph.words(&resolution), expected, "{what}");
        assert_eq!(resolution.outside, far, "{what}");
        let gap = resolution.gaps[0].detail.as_deref().unwrap();
        assert!(gap.contains("send of wire 1.0.0"), "{what}: {gap}");
    }
}

#[test]
fn a_place_that_leads_outside_is_no_use_of_a_definition_here_and_leaves_no_doubt_of_it() {
    let (wire, mail) = (far_send("wire", "1.0.0"), far_send("mail", "1.0.0"));
    let counted = |far: &[OutsideTarget], stated: NamePath| {
        let text = "fn send() {} fn ask() { send() }";
        let graph = Repository::default()
            .file("src/a.rs", "src::a", text, |file| {
                file.declare(DeclarationKind::Function, "fn send() {}", "send");
                let call = Target::Path(stated);
                file.refer(ReferenceRole::Call, "{ send() }", "send", call);
            })
            .graph();
        let reference = graph.reference("src/a.rs", "{ send() }", "send");
        let words = far
            .iter()
            .map(|one| build_outside("far", &one.package, reference, one.clone()));
        let words = words.collect();
        let graph = graph.bound(words);
        let send = graph.symbol("src/a.rs#send()");
        let uses = graph.engine().uses_of(send, None, 10).unwrap();
        (
            uses.proven.len(),
            uses.possible.len(),
            uses.unresolved.len(),
        )
    };
    let guess = || perhaps("send");
    assert_eq!(counted(&[], guess()), (0, 1, 0));
    assert_eq!(counted(from_ref(&wire), guess()), (0, 0, 0));
    assert_eq!(counted(&[], nowhere()), (0, 0, 1));
    assert_eq!(counted(from_ref(&wire), nowhere()), (0, 0, 0));
    // Whichever of the two it is, it is not this one.
    assert_eq!(counted(&[wire, mail], nowhere()), (0, 0, 0));
}

#[test]
fn an_answer_at_a_place_that_a_build_leads_outside_says_where_to() {
    let far = [far_send("wire", "1.0.0")];
    let graph = world_outside(perhaps("linux"), &[], &far);
    let offset = graph.offset("src/a.rs", "{ send() }", "send");
    let at = path("src/a.rs");
    let definition = graph.engine().declaration_at(&at, offset).unwrap();
    let types = graph.engine().type_at(&at, offset).unwrap();
    assert!(definition.result.roots.is_empty());
    assert!(types.result.variants.is_empty());
    for gaps in [definition.gaps(), types.gaps()] {
        let [gap] = gaps else {
            panic!("one gap and not {gaps:?}");
        };
        assert_eq!(gap.reason, GapReason::ExternalPackage);
        assert_eq!(gap.detail.as_deref(), Some("send of wire 1.0.0"));
    }

    // One type, of a function that may not be the one that is called.
    let disputed = world_outside(linux(), &[], &far);
    let definition = disputed.engine().declaration_at(&at, offset).unwrap();
    assert_eq!(definition.found(), Found::Ambiguous);
    let types = disputed.engine().type_at(&at, offset).unwrap();
    let variants = types.result.variants.iter();
    let sure: Vec<_> = variants.map(|one| one.confidence).collect();
    assert_eq!(sure, [Confidence::Possible]);
}

#[test]
fn a_chain_that_goes_through_a_file_of_a_program_is_the_word_of_the_program() {
    let own = |at: &str, grammar: Option<GrammarVersion>| {
        let language = match at {
            "use.rs" => Language::rust(),
            "between.py" => Language::python(),
            "led.php" => Language::php(),
            _ => Language::typescript(),
        };
        let mut file = FactsBuilder::new(language, FileModule::Tree(Vec::new()), "x");
        file.declare(DeclarationKind::Function, "x", "x");
        let mut facts = file.build().unwrap();
        facts.grammar = grammar.unwrap_or(facts.grammar);
        (path(at), facts)
    };
    let files = ["use.rs", "between.py", "led.php", "target.ts"];
    let reader = AdapterProgram::new(
        AdapterId::parse("reader").unwrap(),
        "2.0",
        Digest::of(b"program"),
    );
    let reader = reader.unwrap();
    // Which of the files the program read, if any.
    for by_it in files.map(Some).into_iter().chain([None]) {
        let grammar = |at| (Some(at) == by_it).then(|| reader.grammar());
        let graph = MemoryGraph::of(files.map(|at| own(at, grammar(at))).to_vec()).unwrap();
        let engine = Engine::new(&graph, &Endless);
        let file = |at: &str| graph.file(&path(at)).unwrap().unwrap().file;
        let row = |at: &str| {
            let (file, local) = (file(at).id, LocalId(0));
            graph
                .declaration(SymbolId { file, local })
                .unwrap()
                .unwrap()
        };
        let question = engine.question();
        let steps = [Step {
            site: row("between.py").declaration.site,
            path: path("between.py"),
            what: StepKind::Member,
            address: Some(question.address(&row("led.php"))),
            origin: Origin::Declared,
        }];
        let told = question
            .chain(&steps, &[&file("use.rs"), &file("target.ts")])
            .unwrap();
        let [told] = told.as_slice() else {
            panic!("one word and not {told:?}");
        };
        match told {
            Evidence::Adapter { id, version, .. } => {
                assert!(by_it.is_some());
                assert_eq!((id.as_str(), version.as_str()), ("reader", "2.0"));
            }
            other => {
                assert_eq!(by_it, None);
                assert_eq!(
                    *other,
                    Evidence::Declared {
                        steps: steps.to_vec()
                    }
                );
            }
        }
    }
}
