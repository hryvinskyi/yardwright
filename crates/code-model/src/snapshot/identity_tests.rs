use std::collections::BTreeMap;

use super::{ResolverVersion, Revision, SelectionVersion, SnapshotInputs};
use crate::digest::Digest;
use crate::facts::{FactsVersion, GrammarVersion};
use crate::names::{AdapterId, BuildId, Language, RepositoryId};

fn inputs() -> SnapshotInputs {
    SnapshotInputs {
        repository: RepositoryId::parse("widgets").unwrap(),
        revision: Revision::parse(&"a".repeat(40)).unwrap(),
        build: None,
        selection: SelectionVersion(1),
        facts: FactsVersion(1),
        grammars: BTreeMap::from([(Language::rust(), GrammarVersion("1".into()))]),
        artifacts: BTreeMap::new(),
        adapters: BTreeMap::new(),
        resolver: ResolverVersion(1),
        files: Digest::of(b"files"),
        packages: Digest::of(b"packages"),
        interfaces: Digest::of(b"interfaces"),
        evidence: Digest::of(b"evidence"),
    }
}

#[test]
fn another_input_of_any_kind_makes_another_snapshot() {
    type Edit = fn(&mut SnapshotInputs);
    let edits: [(&str, Edit); 14] = [
        ("repository", |it| {
            it.repository = RepositoryId::parse("gadgets").unwrap();
        }),
        ("revision", |it| {
            it.revision = Revision::parse(&"b".repeat(40)).unwrap();
        }),
        ("build", |it| {
            it.build = Some(BuildId::parse("linux").unwrap());
        }),
        ("selection", |it| it.selection = SelectionVersion(2)),
        ("facts", |it| it.facts = FactsVersion(2)),
        ("the version of a grammar", |it| {
            it.grammars
                .insert(Language::rust(), GrammarVersion("2".into()));
        }),
        ("one grammar more", |it| {
            it.grammars
                .insert(Language::typescript(), GrammarVersion("1".into()));
        }),
        ("artifacts", |it| {
            it.artifacts
                .insert(BuildId::parse("linux").unwrap(), Digest::of(b"index"));
        }),
        ("an adapter named as that grammar", |it| {
            it.adapters
                .insert(AdapterId::parse("typescript").unwrap(), "1".into());
        }),
        ("resolver", |it| it.resolver = ResolverVersion(2)),
        ("files", |it| it.files = Digest::of(b"other")),
        ("packages", |it| it.packages = Digest::of(b"other")),
        ("interfaces", |it| it.interfaces = Digest::of(b"other")),
        ("evidence", |it| it.evidence = Digest::of(b"other")),
    ];
    let mut seen = BTreeMap::from([(inputs().identity(), "nothing")]);
    for (what, edit) in edits {
        let mut changed = inputs();
        edit(&mut changed);
        if let Some(same) = seen.insert(changed.identity(), what) {
            panic!("{what} and {same} give one identity");
        }
    }
}

#[test]
fn the_identity_is_the_same_after_the_inputs_were_sent() {
    let sent = serde_json::to_string(&inputs()).unwrap();
    let received: SnapshotInputs = serde_json::from_str(&sent).unwrap();
    assert_eq!(received.identity(), inputs().identity());
}

#[test]
fn only_the_full_name_of_a_commit_is_a_revision() {
    for (text, whole) in [
        ("a1".repeat(20), true),
        ("a1".repeat(32), true),
        ("a1".repeat(6), false),
        ("A1".repeat(20), false),
        ("g1".repeat(20), false),
    ] {
        assert_eq!(Revision::parse(&text).is_ok(), whole, "{text}");
    }
}
