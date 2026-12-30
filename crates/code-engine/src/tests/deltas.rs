//! What differs between two states of a repository.

use yw_code_model::digest::Digest;
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::Ecosystem;
use yw_code_model::packages::Package;
use yw_code_model::place::{Place, Site, Span};

use super::programs::{changes, program, repository, wide, with_reader};
use super::support::{Graph, a_dependency, a_package, a_root, path};
use crate::{Delta, FileChange, impact};

fn change(before: Option<&str>, after: Option<&str>) -> FileChange {
    FileChange {
        before: before.map(path),
        after: after.map(path),
    }
}

#[test]
fn a_file_of_the_same_bytes_under_another_path_was_renamed() {
    let before = program(&[
        ("changed", "fn a { 1 }"),
        ("gone", "fn b { 1 }"),
        ("old", "fn c { 1 }"),
        ("same", "fn d { 1 }"),
        ("twin", "fn e { 1 }"),
    ]);
    let after = program(&[
        ("changed", "fn a { 2 }"),
        ("fresh", "fn b { 9 }"),
        ("new", "fn c { 1 }"),
        ("same", "fn d { 1 }"),
        ("twin1", "fn e { 1 }"),
        ("twin2", "fn e { 1 }"),
    ]);
    let content = |graph: Graph, at: &[(&str, &str)]| {
        at.iter().fold(graph, |graph, (file, bytes)| {
            let at = path(&format!("src/{file}.rs"));
            let bytes = Digest::of(bytes.as_bytes());
            with_reader(graph, |reader| reader.with_content(&at, bytes))
        })
    };
    let before = content(before, &[("old", "c"), ("twin", "e")]);
    let after = content(after, &[("new", "c"), ("twin1", "e"), ("twin2", "e")]);
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    assert_eq!(
        delta.files,
        [
            change(Some("src/changed.rs"), Some("src/changed.rs")),
            change(None, Some("src/fresh.rs")),
            change(Some("src/gone.rs"), None),
            change(Some("src/old.rs"), Some("src/new.rs")),
            // Nothing says which of two is the one that was there.
            change(Some("src/twin.rs"), None),
            change(None, Some("src/twin1.rs")),
            change(None, Some("src/twin2.rs")),
        ]
    );

    // Whoever knows more of the files says so.
    let told = delta.with_renamed(&path("src/gone.rs"), &path("src/fresh.rs"));
    let pair = change(Some("src/gone.rs"), Some("src/fresh.rs"));
    assert!(told.files.contains(&pair));
    assert_eq!(told.files.len(), 6);
    // A file that is there in both states was not renamed.
    let known = told.clone();
    let told = told.with_renamed(&path("src/same.rs"), &path("src/twin1.rs"));
    assert_eq!(told, known);
}

fn shop(locked: &[&str], requirement: &str, roots: &str) -> Package {
    let mut mail = a_dependency("mail", &[]);
    mail.locked = locked.iter().map(|one| (*one).to_owned()).collect();
    mail.requirement = Some(requirement.to_owned());
    let mut package = a_package("shop", Ecosystem::cargo(), "");
    package.dependencies = vec![mail];
    package.roots = vec![a_root(roots, "")];
    package
}

fn over(package: Package) -> Graph {
    repository(&[("a", "fn send")]).package(package).graph()
}

#[test]
fn packages_and_documents_that_differ_are_changes_of_their_own() {
    let told = |before: Graph, after: Graph| {
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
        let versions = answer.result.changes.iter().map(|change| {
            let dependency = change.dependency.as_ref()?;
            Some((dependency.before.clone(), dependency.after.clone()))
        });
        (changes(&answer.result), versions.collect::<Vec<_>>())
    };
    let versions = |all: &[&str]| Some(all.iter().map(|one| (*one).to_owned()).collect::<Vec<_>>());
    let base = || over(shop(&["1.0"], "^1", "src"));
    let dependency = vec!["dependency changed manifest".to_owned()];

    let raised = told(base(), over(shop(&["2.0"], "^1", "src")));
    let both = Some((versions(&["1.0"]), versions(&["2.0"])));
    assert_eq!(raised, (dependency.clone(), vec![both]));

    let mut without = shop(&[], "^1", "src");
    without.dependencies.clear();
    let gone = told(base(), over(without));
    assert_eq!(gone.1, [Some((versions(&["1.0"]), None))]);

    // Without a lock file the manifest says which versions fit.
    let unlocked = told(over(shop(&[], "^1", "src")), over(shop(&[], "^2", "src")));
    assert_eq!(unlocked.1, [Some((versions(&["^1"]), versions(&["^2"])))]);

    let moved = told(base(), over(shop(&["1.0"], "^1", "lib")));
    assert_eq!(moved.0, ["configuration changed manifest"]);

    let offers = |route: &str, version: &str, line| {
        let site = Site {
            span: Span::default(),
            place: Place { line, column: 1 },
        };
        let fact = InterfaceFact {
            side: Side::Provides,
            protocol: Protocol::Http,
            document: path("api.json"),
            title: "Shop".to_owned(),
            version: Some(version.to_owned()),
            operation: "order".to_owned(),
            method: Some("POST".to_owned()),
            route: Some(route.to_owned()),
            handler: None,
            content: Digest::of(b"as it is"),
            site,
        };
        with_reader(base(), |reader| reader.with_interfaces(vec![fact]))
    };
    let document = "configuration changed api.json;";
    let moved = told(offers("/orders", "1", 1), offers("/order", "2", 1));
    assert_eq!(
        moved.0,
        [
            format!("{document} POST /order added, version 2"),
            format!("{document} POST /orders removed, version 1"),
        ]
    );
    // Neither the place of an operation nor the name of a parameter makes it another one.
    let shifted = told(
        offers("/orders/{id}", "1", 1),
        offers("/orders/{one}", "1", 9),
    );
    assert_eq!(shifted.0, [""; 0]);
    let newer = told(offers("/orders", "1", 1), offers("/orders", "2", 1));
    assert_eq!(newer.0, [format!("{document} version 1 -> 2")]);
    assert_eq!(told(base(), base()).0, [""; 0]);

    // What only became known otherwise is told by whoever took it in.
    let (before, after) = (base(), base());
    let mut delta = Delta::between(&before.reader, &after.reader).unwrap();
    delta.evidence = vec![path("src/a.rs")];
    let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
    assert_eq!(changes(&answer.result), ["evidence changed src/a.rs"]);
}

#[test]
fn an_edit_that_leaves_every_definition_as_it_was_is_no_change_of_one() {
    let before = program(&[("a", "fn one { 1 }\nfn two { 2 }")]);
    let after = program(&[("a", "fn two { 2 }\nfn one { 1 }")]);
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    assert_eq!(delta.files.len(), 1);
    let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
    assert!(changes(&answer.result).is_empty());
}
