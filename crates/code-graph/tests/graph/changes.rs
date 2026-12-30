//! What a change reaches, between two views of one checkout.

use yw_code_graph::{Limits, View};
use yw_code_model::gaps::StopReason;

use crate::support::{Checkout, changes, consumers};

const CARGO: (&str, &str) = (
    "Cargo.toml",
    "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
);

const WIDE: Limits = Limits {
    depth: 2,
    limit: 40,
    bytes: 1024 * 1024,
};

#[test]
fn who_used_what_is_gone_is_found_in_the_state_before_the_change() {
    let checkout = Checkout::of(&[
        CARGO,
        (
            "src/lib.rs",
            "mod store;\nfn consume() { store::removed(); store::changed(); }\n",
        ),
        ("src/store.rs", "pub fn removed() {}\npub fn changed() {}\n"),
    ]);
    checkout.commit();
    checkout.write(
        "src/store.rs",
        "pub fn on_disk(x: u8, y: u16) -> u8 { x }\npub fn changed(x: u8) {}\n",
    );
    let answer = checkout.impact("HEAD", &View::Working, WIDE);
    let mut found = changes(&answer);
    found.sort();
    assert_eq!(
        found,
        [
            "added src/store.rs#on_disk",
            "removed src/store.rs#removed",
            "signature changed src/store.rs#changed -> src/store.rs#changed",
        ]
    );
    let mut told = consumers(&answer);
    told.sort();
    assert_eq!(
        told,
        [
            "before src/lib.rs#consume calls src/store.rs#changed",
            "broken before src/lib.rs#consume calls src/store.rs#removed",
        ]
    );
    // Nothing was staged, and the commit is what it was.
    assert!(changes(&checkout.impact("HEAD", &View::Staged, WIDE)).is_empty());
}

#[test]
fn a_file_that_git_knows_as_renamed_takes_its_definitions_along() {
    let text = |name: &str| {
        let steps: String = (0..20)
            .map(|step| format!("    let _ = {step};\n"))
            .collect();
        format!(
            "pub fn {name}(to: &str) -> usize {{\n{steps}    to.len()\n}}\npub fn close() {{}}\n"
        )
    };
    let checkout = Checkout::of(&[
        CARGO,
        ("src/lib.rs", "pub mod post;\n"),
        ("src/post.rs", &text("send")),
    ]);
    let base = checkout.commit();
    checkout.git(&["mv", "src/post.rs", "src/mail.rs"]);
    checkout.write("src/lib.rs", "pub mod mail;\n");
    // The bytes are others too, so that only the history says that it is the same file.
    checkout.write("src/mail.rs", &text("send").replace("close", "end"));
    checkout.git(&["add", "."]);
    let renamed = |view: &View| {
        let answer = checkout.impact(&base, view, WIDE);
        let told = changes(&answer);
        assert!(
            told.contains(&"moved src/post.rs#send -> src/mail.rs#send".to_owned()),
            "{told:?}"
        );
        assert!(
            told.contains(&"renamed src/post.rs#close -> src/mail.rs#end".to_owned()),
            "{told:?}"
        );
    };
    renamed(&View::Staged);
    renamed(&View::Working);
    renamed(&View::Revision(checkout.commit()));
}

#[test]
fn a_limit_ends_an_answer_and_never_turns_an_edit_into_a_removal() {
    let checkout = Checkout::of(&[("z.php", "<?php\nfunction work() { return 1; }\n")]);
    checkout.commit();
    checkout.write("a.php", "<?php\nfunction first() {}\n");
    checkout.write("z.php", "<?php\nfunction work() { return 2; }\n");
    let small = checkout.impact(
        "HEAD",
        &View::Working,
        Limits {
            depth: 1,
            limit: 1,
            ..WIDE
        },
    );
    assert_eq!(changes(&small), ["added a.php#first"]);
    assert_eq!(small.stopped(), Some(StopReason::Nodes));
    assert!(small.more.is_some());
    assert_eq!(
        changes(&checkout.impact("HEAD", &View::Working, WIDE)),
        ["added a.php#first", "body changed z.php#work -> z.php#work"]
    );
}
