//! What is known of files that did not change themselves.

use yw_code_graph::{Limits, View};
use yw_code_model::answer::ChangeKind;
use yw_code_model::names::Language;
use yw_code_model::publication::Requirements;
use yw_code_model::reader::CoverageLevel;

use crate::builds::{Build, DEFINITION, UTF8, WireDocument, document, occurrence};
use crate::support::Checkout;

const MAIL: &str = "pub struct Mail;\nimpl Mail { pub fn send(&self) {} pub fn seal(&self) {} }\n";
const RUN: &str = "pub fn run() { made!().send(); }\n";
const DESK: &str = "pub fn desk() { made!().seal(); }\n";

const SEND: &str = "tool cargo post 0.1.0 mail/Mail#send().";
const SEAL: &str = "tool cargo post 0.1.0 mail/Mail#seal().";

fn checkout() -> Checkout {
    Checkout::of(&[
        (
            "Cargo.toml",
            "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", "mod desk;\nmod mail;\nmod run;\n"),
        ("src/mail.rs", MAIL),
        ("src/run.rs", RUN),
        ("src/desk.rs", DESK),
    ])
}

/// The index of a build that leads the call in `run` to this method of `mail`.
fn index(mail: &str, run: &str) -> [WireDocument; 3] {
    let defined = |word, symbol| occurrence(mail, word, 0, UTF8, symbol, DEFINITION);
    [
        document(
            "src/mail.rs",
            UTF8,
            vec![defined("send", SEND), defined("seal", SEAL)],
        ),
        document(
            "src/run.rs",
            UTF8,
            vec![occurrence(RUN, "send", 0, UTF8, run, 0)],
        ),
        document(
            "src/desk.rs",
            UTF8,
            vec![occurrence(DESK, "seal", 0, UTF8, SEAL, 0)],
        ),
    ]
}

#[test]
fn a_file_of_which_a_build_says_something_else_is_a_change_of_what_is_known() {
    let checkout = checkout();
    let told = || {
        let view = View::Revision("HEAD".to_owned());
        let answer = checkout.impact("HEAD~1", &view, Limits::default());
        let changes = answer.result.changes.into_iter();
        changes
            .filter(|change| change.kind == ChangeKind::Evidence)
            .map(|change| change.path.unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let first = checkout.commit();
    let before = Build::new(&checkout, "first", &first, &index(MAIL, SEND));
    before.import(&checkout).unwrap();
    checkout.write("notes.md", "Nothing of the code.\n");
    let second = checkout.commit();
    // Where only one of the two was built, no build says that anything is other now.
    assert_eq!(told(), [""; 0]);
    let after = Build::new(&checkout, "second", &second, &index(MAIL, SEAL));
    after.import(&checkout).unwrap();
    assert_eq!(told(), ["src/run.rs"]);
    // The callers lead to a file that is written anew: the code is other, not what is known of it.
    let mail = MAIL.replace("pub fn send", "pub fn stamp(&self) {} pub fn send");
    checkout.write("src/mail.rs", &mail);
    let third = checkout.commit();
    let after = Build::new(&checkout, "third", &third, &index(&mail, SEAL));
    after.import(&checkout).unwrap();
    assert_eq!(told(), [""; 0]);
}

/// A file counts as bound by a build only as long as the word of the build is a proof for it.
#[test]
fn local_files_are_covered_by_a_build_of_their_commit_until_something_near_them_changed() {
    let checkout = checkout();
    let revision = checkout.commit();
    let build = Build::new(&checkout, "debug", &revision, &index(MAIL, SEND));
    build.import(&checkout).unwrap();
    let required = Requirements {
        languages: [(Language::rust(), CoverageLevel::Semantic)].into(),
    };
    let below = || {
        let done = checkout
            .graph
            .synchronise_requiring(&View::Working, &required);
        let below = done.unwrap().below.into_iter();
        below.map(|file| file.path.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(below(), ["src/lib.rs"]);
    let status = checkout.graph.status(&View::Working).unwrap();
    let coverage = &status.kept.unwrap().coverage;
    assert_eq!(coverage.languages[&Language::rust()].semantic, 3);
    checkout.write(
        "src/lib.rs",
        "mod desk;\nmod mail;\npub mod run;\nmod far;\n",
    );
    assert_eq!(
        below(),
        ["src/desk.rs", "src/lib.rs", "src/mail.rs", "src/run.rs"]
    );
}

/// The graph holds no text of these, and yet they decide where names lead.
#[test]
fn a_manifest_and_a_file_too_large_to_read_end_what_a_build_proved() {
    let checkout = checkout();
    let large = |last: &str| format!("{}\npub fn {last}() {{}}\n", "// long\n".repeat(270_000));
    checkout.write("src/large.rs", &large("one"));
    let revision = checkout.commit();
    let build = Build::new(&checkout, "debug", &revision, &index(MAIL, SEND));
    build.import(&checkout).unwrap();
    let is_proven = || {
        let answer = checkout.explore("Mail::send");
        let mut links = answer.result.links.iter();
        links.any(|link| link.relation().words() == "calls")
    };
    assert!(is_proven());
    let manifest = "[package]\nname = \"post\"\nversion = \"0.1.0\"\n";
    checkout.write("Cargo.toml", &format!("{manifest}build = \"make.rs\"\n"));
    assert!(!is_proven());
    checkout.write("Cargo.toml", manifest);
    assert!(is_proven());
    checkout.write("src/large.rs", &large("two"));
    assert!(!is_proven());
}
