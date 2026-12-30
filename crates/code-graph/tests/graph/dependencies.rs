//! What changes when a package is needed otherwise than before.

use yw_code_graph::{Limits, View};
use yw_code_model::answer::{Answer, ChangeKind, Impact};
use yw_code_model::evidence::{Confidence, Evidence};

use crate::support::{Checkout, consumers, path};

const MANIFEST: &str = "[package]
name = \"post\"
version = \"0.1.0\"

[dependencies]
letters = \"1\"
";

fn lock(version: &str) -> String {
    format!(
        "version = 4

[[package]]
name = \"letters\"
version = \"{version}\"
source = \"registry+https://example.com/index\"

[[package]]
name = \"post\"
version = \"0.1.0\"
dependencies = [\"letters\"]
"
    )
}

type Versions = Option<Vec<String>>;

/// The packages that are needed otherwise, each with its versions before and after.
fn packages(answer: &Answer<Impact>) -> Vec<(&str, Versions, Versions)> {
    let changes = answer.result.changes.iter();
    changes
        .filter(|change| change.kind == ChangeKind::Dependency)
        .map(|change| {
            let of = change.dependency.as_ref().unwrap();
            (of.package.as_str(), of.before.clone(), of.after.clone())
        })
        .collect()
}

#[test]
fn another_locked_version_names_both_and_reaches_the_imports_of_the_package() {
    let checkout = Checkout::of(&[
        ("Cargo.toml", MANIFEST),
        ("Cargo.lock", &lock("1.2.0")),
        (
            "src/lib.rs",
            "mod desk;\nuse letters::Envelope;\npub fn send(one: Envelope) {}\n",
        ),
        (
            "src/desk.rs",
            "use std::fmt;\npub fn seal() {\n    use letters::Stamp as Mark;\n}\n",
        ),
        ("src/idle.rs", "pub fn idle() {}\n"),
    ]);
    checkout.commit();
    checkout.write("Cargo.lock", &lock("1.3.0"));
    let answer = checkout.impact("HEAD", &View::Working, Limits::default());
    let version = |text: &str| Some(vec![text.to_owned()]);
    assert_eq!(
        packages(&answer),
        [("letters", version("1.2.0"), version("1.3.0"))]
    );
    assert_eq!(
        consumers(&answer),
        [
            "before src/desk.rs#<file> depends on Cargo.toml#letters",
            "before src/lib.rs#<file> depends on Cargo.toml#letters",
        ]
    );
    for (one, line) in answer.result.consumers.iter().zip([3, 2]) {
        assert_eq!(one.link.at().place.line, line);
        assert_eq!(one.link.confidence(), Confidence::Proven);
        let named = Evidence::Manifest {
            path: path("Cargo.toml"),
            package: "letters".into(),
            required: Some("1".into()),
            locked: vec!["1.2.0".into()],
            provided: None,
        };
        assert_eq!(one.link.evidence(), [named]);
        let mut nodes = answer.result.nodes.iter();
        let package = nodes.find(|node| node.key == *one.link.to()).unwrap();
        assert_eq!(package.address.site.place.line, 6);
    }
}

#[test]
fn a_package_that_is_new_is_told_with_its_requirement_and_who_imports_it_now() {
    let checkout = Checkout::of(&[
        ("Cargo.toml", MANIFEST),
        ("src/lib.rs", "pub fn send() {}\n"),
    ]);
    checkout.commit();
    checkout.write("Cargo.toml", &format!("{MANIFEST}stamps = \"0.4\"\n"));
    checkout.write("src/lib.rs", "use stamps::Stamp;\npub fn send() {}\n");
    let answer = checkout.impact("HEAD", &View::Working, Limits::default());
    assert_eq!(
        packages(&answer),
        [("stamps", None, Some(vec!["0.4".to_owned()]))]
    );
    assert_eq!(
        consumers(&answer),
        ["after src/lib.rs#<file> depends on Cargo.toml#stamps"]
    );
}

#[test]
fn a_feature_that_switches_on_something_else_reaches_the_files_with_code_under_it() {
    let with = |fast: &str| format!("{MANIFEST}\n[features]\nfast = [{fast}]\nloud = []\n");
    let checkout = Checkout::of(&[
        ("Cargo.toml", &with("")),
        (
            "src/lib.rs",
            "mod desk;\n#[cfg(feature = \"fast\")]\npub fn send() {}\n",
        ),
        (
            "src/desk.rs",
            "#[cfg(feature = \"loud\")]\npub fn seal() {}\n",
        ),
    ]);
    checkout.commit();
    checkout.write("Cargo.toml", &with("\"letters/quick\""));
    let answer = checkout.impact("HEAD", &View::Working, Limits::default());
    assert_eq!(
        consumers(&answer),
        ["before src/lib.rs#<file> depends on Cargo.toml#post"]
    );
}
