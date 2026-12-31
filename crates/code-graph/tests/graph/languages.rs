//! One name in several languages, and names that an import changes.

use yw_code_model::answer::Found;

use crate::support::{Checkout, links, roots, uses, written};

const CARGO: (&str, &str) = (
    "Cargo.toml",
    "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
);

const COMPOSER: (&str, &str) = (
    "composer.json",
    r#"{"name": "acme/post", "autoload": {"psr-4": {"Acme\\": "src/"}, "files": ["src/a.php", "src/b.php"]}}"#,
);

const PYPROJECT: (&str, &str) = (
    "pyproject.toml",
    "[project]\nname = \"post\"\nversion = \"0.1.0\"\n",
);

/// `run` holds `send` as a value and calls it, in each file by itself.
const RUST: (&str, &str) = (
    "src/lib.rs",
    "pub fn send() {}\npub fn run() { let saved = send; send(); saved(); }\n",
);
const PHP: (&str, &str) = (
    "client.php",
    "<?php\nfunction send() {}\nfunction run() { $saved = send(...); send(); return $saved; }\n",
);
const TYPESCRIPT: (&str, &str) = (
    "client.ts",
    "export function send() {}\nexport function run() { const saved = send; send(); return saved; }\n",
);
const JAVASCRIPT: (&str, &str) = (
    "other.js",
    "export function send() {}\nexport function run() { const saved = send; send(); return saved; }\n",
);
const PYTHON: (&str, &str) = (
    "client.py",
    "def send():\n    pass\n\n\ndef run():\n    saved = send\n    send()\n    return saved\n",
);

#[test]
fn a_value_is_referenced_and_a_call_calls_and_no_name_alone_joins_two_languages() {
    let sources = [RUST, PHP, TYPESCRIPT, JAVASCRIPT, PYTHON];
    let checkout = Checkout::of(&sources);
    checkout.write(CARGO.0, CARGO.1);
    let all = checkout.explore("send()");
    assert_eq!(all.found(), Found::Ambiguous);
    let mut expected: Vec<_> = sources
        .iter()
        .map(|(path, _)| format!("{path}#send"))
        .collect();
    expected.sort();
    assert_eq!(roots(&all), expected);
    assert!(all.result.links.is_empty(), "a choice claims no relation");
    for (path, _) in sources {
        let mut found = uses(&checkout.explore(&format!("{path}#send")));
        found.sort();
        assert_eq!(
            found,
            [
                format!("{path}#run calls {path}#send"),
                format!("{path}#run references {path}#send"),
            ]
        );
    }
}

#[test]
fn two_languages_are_joined_by_an_import_of_the_file() {
    let checkout = Checkout::of(&[
        ("service.ts", "export function deliver(): void {}\n"),
        ("stranger.js", "export function first() { deliver(); }\n"),
    ]);
    let ask = || uses(&checkout.explore("service.ts#deliver"));
    assert_eq!(ask(), [""; 0]);
    checkout.write(
        "friend.js",
        "import { deliver } from './service.ts';\nexport function second() { deliver(); }\n",
    );
    let found = ask();
    assert!(
        found.contains(&"friend.js#second calls service.ts#deliver".to_owned()),
        "{found:?}"
    );
    assert!(
        found.iter().all(|link| link.starts_with("friend.js")),
        "{found:?}"
    );
}

/// `user` imports `send` of `a` under another name and calls it by that. `b` has a `send` too.
struct Aliased<'a> {
    manifest: Option<(&'a str, &'a str)>,
    a: (&'a str, &'a str),
    b: (&'a str, &'a str),
    user: (&'a str, &'a str),
}

fn an_alias_leads_to_what_was_imported(case: &Aliased<'_>) {
    let files: Vec<_> = case
        .manifest
        .into_iter()
        .chain([case.a, case.b, case.user])
        .collect();
    let checkout = Checkout::of(&files);
    let call = format!("{}#run calls {}#send", case.user.0, case.a.0);
    let answer = checkout.explore(&format!("{}#send", case.a.0));
    let found = links(&answer);
    let at = found.iter().position(|link| *link == call);
    let at = at.unwrap_or_else(|| panic!("{call}: {found:?}"));
    assert_eq!(
        written(&answer, &files)[at],
        "deliver",
        "a call stands where its text does"
    );
    let other = uses(&checkout.explore(&format!("{}#send", case.b.0)));
    assert_eq!(other, [""; 0]);
}

#[test]
fn an_alias_leads_to_what_was_imported_and_not_to_the_same_name_elsewhere() {
    for case in [
        Aliased {
            manifest: Some(CARGO),
            a: ("src/a.rs", "pub fn send() {}\n"),
            b: ("src/b.rs", "pub fn send() {}\n"),
            user: (
                "src/lib.rs",
                "mod a;\nmod b;\nuse a::send as deliver;\npub fn run() { deliver(); }\n",
            ),
        },
        Aliased {
            manifest: Some(COMPOSER),
            a: (
                "src/a.php",
                "<?php\nnamespace Acme\\A;\nfunction send() {}\n",
            ),
            b: (
                "src/b.php",
                "<?php\nnamespace Acme\\B;\nfunction send() {}\n",
            ),
            user: (
                "src/user.php",
                "<?php\nnamespace Acme;\nuse function Acme\\A\\send as deliver;\nfunction run() { deliver(); }\n",
            ),
        },
        Aliased {
            manifest: None,
            a: ("a.ts", "export function send() {}\n"),
            b: ("b.ts", "export function send() {}\n"),
            user: (
                "user.ts",
                "import { send as deliver } from './a';\nexport function run() { deliver(); }\n",
            ),
        },
        Aliased {
            manifest: None,
            a: ("a.js", "export function send() {}\n"),
            b: ("b.js", "export function send() {}\n"),
            user: (
                "user.js",
                "import { send as deliver } from './a.js';\nexport function run() { deliver(); }\n",
            ),
        },
        Aliased {
            manifest: Some(PYPROJECT),
            a: ("a.py", "def send():\n    pass\n"),
            b: ("b.py", "def send():\n    pass\n"),
            user: (
                "user.py",
                "from a import send as deliver\n\n\ndef run():\n    deliver()\n",
            ),
        },
    ] {
        an_alias_leads_to_what_was_imported(&case);
    }
}
