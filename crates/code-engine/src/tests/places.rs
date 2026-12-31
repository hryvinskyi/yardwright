//! Definitions by a place or by a bare name.

use yw_code_model::answer::{Answer, Exploration, Found, FoundBy};
use yw_code_model::evidence::{Confidence, Relation};
use yw_code_model::facts::{DeclarationKind, NameGround, ReferenceRole, Target};
use yw_code_model::fakes::leads_to;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;

use super::support::{Graph, Repository, a_package, build, candidate, one_of, path, tree};
use crate::EngineError;

/// The roots of an answer, each with the package it is of.
fn roots(answer: &Answer<Exploration>) -> Vec<(String, Option<String>)> {
    let node = |key| answer.result.nodes.iter().find(|node| node.key == key);
    answer
        .result
        .roots
        .iter()
        .map(|root| {
            (
                format!("{}#{}", root.address.path, root.address.qualified),
                node(root.address.key()).unwrap().package.clone(),
            )
        })
        .collect()
}

fn two_packages() -> Graph {
    let text = "fn send() {}";
    ["mail", "chat"]
        .iter()
        .fold(Repository::default(), |all, name| {
            all.package(a_package(&format!("acme-{name}"), Ecosystem::cargo(), name))
                .file(&format!("{name}/lib.rs"), name, text, |file| {
                    file.declare(DeclarationKind::Function, text, "send");
                })
        })
        .file("own.rs", "own", "fn other() {}", |file| {
            file.declare(DeclarationKind::Function, "fn other() {}", "other");
        })
        .graph()
}

#[test]
fn a_bare_name_that_two_packages_declare_is_a_choice_of_addresses_and_claims_no_relation() {
    let graph = two_packages();
    let named = |name| graph.engine().declarations_named(name).unwrap();
    let send = named("send");
    assert_eq!(send.found(), Found::Ambiguous);
    assert_eq!(
        roots(&send),
        [
            ("chat/lib.rs#send".to_owned(), Some("acme-chat".to_owned())),
            ("mail/lib.rs#send".to_owned(), Some("acme-mail".to_owned())),
        ]
    );
    assert!(
        send.result
            .roots
            .iter()
            .all(|root| root.found_by == FoundBy::Name)
    );
    assert!(send.result.links.is_empty());

    let other = named("other");
    assert_eq!(other.found(), Found::Yes);
    assert_eq!(roots(&other), [("own.rs#other".to_owned(), None)]);
    assert_eq!(named("nobody").found(), Found::No);
}

#[test]
fn a_type_is_named_once_however_many_blocks_give_it_members() {
    let text = "struct Store; impl Store {}";
    let graph = Repository::default()
        .file("a.rs", "a", text, |file| {
            file.declare(DeclarationKind::Type, "struct Store;", "Store");
            file.declare(DeclarationKind::Implementation, "impl Store {}", "Store")
                .target = Some(leads_to(tree("a"), "Store", NameGround::SameFile));
        })
        .graph();
    let store = graph.engine().declarations_named("Store").unwrap();
    assert_eq!(store.found(), Found::Yes);
}

const TEXT: &str = "fn linux() {} fn macos() {} fn ask() { send(); linux() }";

fn calls() -> Graph {
    let graph = Repository::default()
        .file("a.rs", "a", TEXT, |file| {
            file.declare(DeclarationKind::Function, "fn linux() {}", "linux");
            file.declare(DeclarationKind::Function, "fn macos() {}", "macos");
            file.declare(
                DeclarationKind::Function,
                "fn ask() { send(); linux() }",
                "ask",
            );
            let gone = leads_to(tree("gone"), "send", NameGround::Import);
            file.refer(ReferenceRole::Call, "{ send()", "send", Target::Path(gone));
            let linux = one_of(vec![candidate(tree("a"), "linux", NameGround::SameFile, 0)]);
            file.refer(
                ReferenceRole::Call,
                "; linux()",
                "linux",
                Target::Path(linux),
            );
        })
        .graph();
    let send = graph.reference("a.rs", "{ send()", "send");
    let words = ["linux", "macos"]
        .map(|name| build(name, name, send, graph.symbol(&format!("a.rs#{name}()"))));
    graph.bound(words.to_vec())
}

fn at(graph: &Graph, piece: &str, name: &str) -> Answer<Exploration> {
    graph
        .engine()
        .declaration_at(&path("a.rs"), graph.offset("a.rs", piece, name))
        .unwrap()
}

#[test]
fn a_place_leads_to_the_definition_that_stands_there_or_that_its_name_means() {
    let graph = calls();
    for piece in ["fn linux", "; linux()"] {
        let answer = at(&graph, piece, "linux");
        assert_eq!(answer.found(), Found::Yes, "{piece}");
        assert_eq!(roots(&answer), [("a.rs#linux".to_owned(), None)], "{piece}");
        assert_eq!(answer.result.roots[0].found_by, FoundBy::Address);
    }
    let call = at(&graph, "; linux()", "linux");
    let link = &call.result.links[0];
    assert_eq!(
        (link.relation(), link.confidence()),
        (Relation::Calls, Confidence::Proven)
    );
    assert_eq!(link.to(), &call.result.roots[0].address.key());
    let nothing = at(&graph, "() {}", "{");
    assert_eq!(nothing.found(), Found::Incomplete);
}

#[test]
fn a_place_that_two_builds_bind_differently_is_ambiguous_and_its_links_are_only_possible() {
    let answer = at(&calls(), "{ send()", "send");
    assert_eq!(answer.found(), Found::Ambiguous);
    assert_eq!(
        answer.gaps().last().unwrap().reason,
        GapReason::ConflictingEvidence
    );
    let relations: Vec<Relation> = answer
        .result
        .links
        .iter()
        .map(|link| link.relation())
        .collect();
    assert_eq!(relations, [Relation::MayCall, Relation::MayCall]);
}

#[test]
fn a_place_that_the_snapshot_does_not_have_is_refused() {
    let graph = calls();
    let engine = graph.engine();
    assert!(matches!(
        engine.type_at(&path("gone.rs"), 0),
        Err(EngineError::NoSuchFile(_))
    ));
    assert!(matches!(
        engine.declaration_at(&path("a.rs"), 9_999),
        Err(EngineError::NoSuchPlace { offset: 9_999, .. })
    ));
}
