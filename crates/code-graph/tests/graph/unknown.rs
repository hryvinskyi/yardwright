//! What is not known is told with its reason and its place, and keeps nothing from being said not to
//! exist.

use yw_code_model::answer::Found;

use crate::support::{Checkout, gaps, roots, uses};

const CARGO: (&str, &str) = (
    "Cargo.toml",
    "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
);

#[test]
fn nothing_is_none_only_where_all_was_read() {
    let checkout = Checkout::of(&[
        CARGO,
        ("src/lib.rs", "pub fn send() {}\n"),
        ("README.md", "How to send.\n"),
        ("logo.png", "\u{1}"),
    ]);
    let absent = checkout.explore("absent()");
    assert_eq!((absent.found(), gaps(&absent)), (Found::No, Vec::new()));

    checkout.write("notes.zig", "pub fn absent() void {}\n");
    let absent = checkout.explore("absent()");
    assert_eq!(absent.found(), Found::Incomplete);
    let told = gaps(&absent);
    assert!(!told.is_empty());
    for gap in told {
        assert!(gap.ends_with(" notes.zig"), "{gap}");
    }
    checkout.remove("notes.zig");

    checkout.write("src/lib.rs", "pub fn send() {}\n\npub fn bad( :\n");
    let absent = checkout.explore("absent()");
    assert_eq!(absent.found(), Found::Incomplete);
    let told = gaps(&absent);
    assert!(!told.is_empty());
    for gap in told {
        assert_eq!(gap, "GrammarError src/lib.rs:3");
    }
    assert_eq!(roots(&checkout.explore("send()")), ["src/lib.rs#send"]);
}

#[test]
fn a_file_that_nothing_reads_hides_only_what_it_names() {
    let checkout = Checkout::of(&[
        (
            "composer.json",
            r#"{"name": "acme/shop", "autoload": {"psr-4": {"App\\": "src/"}}}"#,
        ),
        (
            "src/Mail/Sender.php",
            "<?php\nnamespace App\\Mail;\nclass Sender {}\n",
        ),
    ]);
    for (file, text, question, is_hidden) in [
        (
            "config/services.yaml",
            "services:\n    App\\Mail\\Queue: ~\n",
            "src/Mail/Sender.php#Sender",
            false,
        ),
        (
            "config/services.yaml",
            "services:\n    App\\Mail\\Sender: ~\n",
            "src/Mail/Sender.php#Sender",
            true,
        ),
        ("deploy.sh", "publish --all\n", "absent()", false),
        ("deploy.sh", "publish && absent\n", "absent()", true),
    ] {
        checkout.write(file, text);
        let answer = checkout.explore(question);
        let told = gaps(&answer);
        if is_hidden {
            assert!(
                told.iter().any(|gap| gap.ends_with(&format!(" {file}"))),
                "{question} beside {text:?}: {told:?}"
            );
        } else {
            assert_eq!(told, [""; 0], "{question} beside {text:?}");
        }
        if question == "absent()" {
            let expected = if is_hidden {
                Found::Incomplete
            } else {
                Found::No
            };
            assert_eq!(answer.found(), expected, "{text:?}");
        } else {
            assert_eq!(uses(&answer), [""; 0]);
        }
        checkout.remove(file);
    }
}

#[test]
fn data_hides_nothing_whatever_its_bytes_spell() {
    let checkout = Checkout::of(&[
        ("client.php", "<?php\nclass Sender {}\n"),
        ("state.bin", "\0 Sender absent"),
    ]);
    let unused = checkout.explore("client.php#Sender");
    assert_eq!((uses(&unused), gaps(&unused)), (Vec::new(), Vec::new()));
    let absent = checkout.explore("absent()");
    assert_eq!((absent.found(), gaps(&absent)), (Found::No, Vec::new()));
}

#[test]
fn code_that_hides_something_leaves_a_gap_where_it_stands() {
    let rust = "#[cfg(unix)]
fn stamp() -> u8 { 1 }
#[cfg(not(unix))]
fn stamp() -> u8 { 2 }
pub fn read() -> u8 { stamp() }
macro_rules! twice { ($e:expr) => { $e; $e } }
fn send() {}
pub fn expand() { twice!(send()); }
";
    let php = "<?php
class Bus {
    public function handle(): void {}
    public function run(string $method): void {
        $this->$method();
    }
}
";
    let checkout = Checkout::of(&[CARGO, ("src/lib.rs", rust), ("bus.php", php)]);
    for (question, gap) in [
        ("src/lib.rs#read", "Conditional src/lib.rs:5"),
        ("src/lib.rs#expand", "MacroCall src/lib.rs:8"),
        ("bus.php#Bus::run", "DynamicName bus.php:5"),
    ] {
        let answer = checkout.explore(question);
        assert_eq!(answer.found(), Found::Yes, "{question}");
        let told = gaps(&answer);
        assert!(told.contains(&gap.to_owned()), "{question}: {told:?}");
    }
    // What the macro hides is no use, and the answer does not say that there is none.
    let hidden = checkout.explore("src/lib.rs#send");
    assert_eq!(uses(&hidden), [""; 0]);
    assert!(!hidden.gaps().is_empty());
}
