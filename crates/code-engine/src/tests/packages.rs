//! Names that are counted from a source root, and names that lead into a package.

use yw_code_model::facts::{DeclarationKind, ModuleRef, NameGround, ReferenceRole, Target};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;
use yw_code_model::packages::{Dependency, SourceRoot};
use yw_code_model::reader::OutsideTarget;

use super::support::{
    Graph, Repository, a_dependency, a_package, a_root, absolute, caller, candidate, directory,
    imported, namespace, one_of, package_module, root, told, tree,
};

fn sender(file: &mut FactsBuilder) {
    file.declare(DeclarationKind::Function, "fn send() {}", "send");
}

/// Two packages, `app` built from `mail` under the name `post` and from one that is not here.
fn workspace(module: ModuleRef, at: &str, own: &str) -> Graph {
    let mut app = a_package("acme-app", Ecosystem::cargo(), "app");
    app.roots = vec![
        a_root("app/src", "acme_app"),
        SourceRoot {
            each_file_alone: true,
            ..a_root("app/tests", "")
        },
    ];
    app.dependencies = vec![
        Dependency {
            local: Some(directory("mail")),
            ..a_dependency("acme-mail", &["post"])
        },
        Dependency {
            locked: vec!["1.2.0".to_owned(), "2.0.1".to_owned()],
            ..a_dependency("left-pad", &[])
        },
        a_dependency("queue-client", &["Queue::Client", "Queue::Wire"]),
    ];
    let mut mail = a_package("acme-mail", Ecosystem::cargo(), "mail");
    mail.roots = vec![a_root("mail/src", "acme_mail")];
    let text = "fn ask() { send() }";
    Repository::default()
        .package(app)
        .package(mail)
        .file("app/src/lib.rs", "app::src", "fn send() {}", sender)
        .file("app/src/net.rs", "app::src::net", "fn send() {}", sender)
        .file(
            "app/tests/other.rs",
            "app::tests::other",
            "fn send() {}",
            sender,
        )
        .file(
            "app/tests/help.rs",
            "app::tests::help",
            "fn send() {}",
            sender,
        )
        .file("mail/src/lib.rs", "mail::src", "fn send() {}", sender)
        .file("mail/src/net.rs", "mail::src::net", "fn send() {}", sender)
        .file(at, own, text, |file| {
            file.child(tree("app::tests::help"), Vec::new());
            let path = imported(module, "send");
            caller(file, text, "ask", "send", Target::Path(path));
        })
        .graph()
}

#[test]
fn a_module_is_counted_from_the_root_that_holds_the_file_or_from_the_package_that_is_named() {
    let gap = &[GapReason::UnresolvedName][..];
    for (module, expected) in [
        (root(""), told(&["proven app/src/lib.rs#send()"], &[])),
        (root("net"), told(&["proven app/src/net.rs#send()"], &[])),
        (
            absolute("acme_app::net"),
            told(&["proven app/src/net.rs#send()"], &[]),
        ),
        (
            absolute("post"),
            told(&["proven mail/src/lib.rs#send()"], &[]),
        ),
        (
            absolute("post::net"),
            told(&["proven mail/src/net.rs#send()"], &[]),
        ),
        (
            package_module("post", "net"),
            told(&["proven mail/src/net.rs#send()"], &[]),
        ),
        (absolute("acme_mail"), told(&[], gap)),
        (absolute("post::gone"), told(&[], gap)),
        (absolute("nobody"), told(&[], gap)),
    ] {
        let graph = workspace(module.clone(), "app/src/ask.rs", "app::src::ask");
        let answer = graph.told("app/src/ask.rs", "{ send() }", "send");
        assert_eq!(answer, expected, "{module:?}");
    }
}

#[test]
fn a_file_that_is_a_program_of_its_own_sees_only_the_modules_it_declares() {
    let gap = &[GapReason::UnresolvedName][..];
    for (module, expected) in [
        ("help", told(&["proven app/tests/help.rs#send()"], &[])),
        ("other", told(&[], gap)),
        ("", told(&[], gap)),
    ] {
        let graph = workspace(root(module), "app/tests/ask.rs", "app::tests::ask");
        let answer = graph.told("app/tests/ask.rs", "{ send() }", "send");
        assert_eq!(answer, expected, "{module}");
    }
}

#[test]
fn a_name_of_a_package_that_is_not_here_is_told_with_its_locked_versions() {
    for (module, package, locked) in [
        (
            absolute("left-pad::deep"),
            "left-pad",
            &["1.2.0", "2.0.1"][..],
        ),
        (
            package_module("left-pad", ""),
            "left-pad",
            &["1.2.0", "2.0.1"],
        ),
        (namespace("Queue::Wire::Frame"), "queue-client", &[]),
    ] {
        let graph = workspace(module.clone(), "app/src/ask.rs", "app::src::ask");
        let resolution = graph.resolution("app/src/ask.rs", "{ send() }", "send");
        assert_eq!(
            graph.words(&resolution),
            told(&[], &[GapReason::ExternalPackage])
        );
        let detail = resolution.gaps[0].detail.as_deref().unwrap();
        for version in locked {
            assert!(detail.contains(version), "{detail}");
        }
        let outside = OutsideTarget {
            ecosystem: Ecosystem::cargo(),
            package: package.to_owned(),
            module: Some(module),
            name: "send".to_owned(),
            versions: locked.iter().map(|version| (*version).to_owned()).collect(),
        };
        assert_eq!(resolution.outside, [outside]);
    }
}

#[test]
fn a_package_that_is_imported_as_a_whole_is_told_by_its_own_name() {
    let mut app = a_package("acme-app", Ecosystem::python(), "");
    app.roots = vec![a_root("src", "")];
    app.dependencies = vec![a_dependency("requests", &[])];
    let graph = Repository::default()
        .package(app)
        .file("src/app.py", "src::app", "import requests", |file| {
            let whole = Target::Path(imported(absolute(""), "requests"));
            file.refer(ReferenceRole::Import, "import requests", "requests", whole);
        })
        .graph();
    let resolution = graph.resolution("src/app.py", "import requests", "requests");
    assert_eq!(resolution.outside[0].package, "requests");
}

#[test]
fn a_glob_beside_one_that_leads_outside_is_only_possible_and_both_are_told() {
    let mut app = a_package("acme-app", Ecosystem::cargo(), "");
    app.roots = vec![a_root("src", "acme_app")];
    app.dependencies = vec![a_dependency("wire", &[])];
    let text = "fn ask() { send() }";
    let graph = Repository::default()
        .package(app)
        .file("src/a.rs", "src::a", "fn send() {}", sender)
        .file("src/ask.rs", "src::ask", text, |file| {
            let path = one_of(vec![
                candidate(root("a"), "send", NameGround::Glob, 0),
                candidate(absolute("wire"), "send", NameGround::Glob, 0),
            ]);
            caller(file, text, "ask", "send", Target::Path(path));
        })
        .graph();
    let resolution = graph.resolution("src/ask.rs", text, "send");
    assert_eq!(
        graph.words(&resolution),
        told(&["possible src/a.rs#send()"], &[GapReason::ExternalPackage])
    );
    assert_eq!(resolution.outside.len(), 1);
}
