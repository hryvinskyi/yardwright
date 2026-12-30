//! What a change reaches, between two views of one checkout.

use yw_code_graph::{Limits, View};
use yw_code_model::gaps::{Gap, GapReason, StopReason};

use crate::support::{Checkout, changes, consumers, path};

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

#[test]
fn what_a_file_does_not_offer_any_more_is_broken_for_who_takes_it() {
    let users = [
        (
            "user.ts",
            "import { one } from \"./word\";\nimport { two } from \"./list\";\n\
             export function go() { one(); two(); }\n",
        ),
        (
            "user.js",
            "const { three } = require(\"./object\");\nfunction run() { three(); }\n",
        ),
    ];
    let checkout = Checkout::of(&users);
    checkout.write("word.ts", "export function one() {}\n");
    checkout.write("list.ts", "function two() {}\nexport { two };\n");
    checkout.write(
        "object.js",
        "function three() {}\nmodule.exports = { three };\n",
    );
    checkout.commit();
    checkout.write("word.ts", "function one() {}\n");
    checkout.write("list.ts", "function two() {}\n");
    checkout.write("object.js", "function three() {}\n");
    let answer = checkout.impact("HEAD", &View::Working, WIDE);
    let mut told = changes(&answer);
    // The lines that name `two` and `three` are of no definition, and gone too.
    told.retain(|one| one != "body changed ");
    assert_eq!(
        told,
        [
            "signature changed list.ts#two -> list.ts#two",
            "signature changed object.js#three -> object.js#three",
            "signature changed word.ts#one -> word.ts#one",
        ]
    );
    let mut calls = consumers(&answer);
    calls.retain(|one| one.contains(" calls "));
    calls.sort();
    assert_eq!(
        calls,
        [
            "broken before user.js#run calls object.js#three",
            "broken before user.ts#go calls list.ts#two",
            "broken before user.ts#go calls word.ts#one",
        ]
    );
}

#[test]
fn a_use_is_broken_where_its_package_names_a_file_that_is_gone() {
    let user = "import { home } from \"kit/home\";\nexport function go() { home(); }\n";
    let checkout = Checkout::of(&[
        (
            "package.json",
            "{\"name\":\"top\",\"workspaces\":[\"packages/*\"]}",
        ),
        (
            "packages/app/package.json",
            "{\"name\":\"app\",\"version\":\"1.0.0\",\"dependencies\":{\"kit\":\"^1.0.0\"}}",
        ),
        (
            "packages/kit/package.json",
            "{\"name\":\"kit\",\"version\":\"1.0.0\",\"exports\":{\"./home\":\"./src/home.ts\"}}",
        ),
        ("packages/app/user.ts", user),
        ("packages/kit/src/home.ts", "export function home() {}\n"),
    ]);
    checkout.commit();
    checkout.remove("packages/kit/src/home.ts");
    let mut told = consumers(&checkout.impact("HEAD", &View::Working, WIDE));
    told.retain(|one| one.contains(" calls "));
    assert_eq!(
        told,
        ["broken before packages/app/user.ts#go calls packages/kit/src/home.ts#home"]
    );
}

#[test]
fn a_use_is_not_surely_broken_where_what_it_goes_by_is_not_known_any_more() {
    let named = "import { home } from \"kit/home-icon\";\nexport function go() { home(); }\n";
    let rows: [(&[_], &[_], &str, &[_], _); 2] = [
        (
            &[
                ("queue.ts", "export class Queue { start() {} stay() {} }\n"),
                (
                    "user.ts",
                    "import { Queue } from \"./queue\";\nexport function go(q: Queue) { q.start(); }\n",
                ),
            ],
            &[
                ("queue.ts", "export class Queue { stay() {} }\n"),
                ("user.ts", "export function go(q) { q.start(); }\n"),
            ],
            "user.ts",
            &["before user.ts#go calls queue.ts#Queue::start"],
            (GapReason::UnknownReceiver, "user.ts"),
        ),
        // The pattern takes a name apart in the middle of a part, which is not read.
        (
            &[
                (
                    "package.json",
                    "{\"name\":\"top\",\"workspaces\":[\"packages/*\"]}",
                ),
                (
                    "packages/app/package.json",
                    "{\"name\":\"app\",\"version\":\"1.0.0\",\"dependencies\":{\"kit\":\"^1.0.0\"}}",
                ),
                (
                    "packages/kit/package.json",
                    "{\"name\":\"kit\",\"version\":\"1.0.0\",\"exports\":{\"./*\":\"./src/*.ts\"}}",
                ),
                ("packages/app/user.ts", named),
                ("packages/kit/src/own.ts", named),
                (
                    "packages/kit/src/home-icon.ts",
                    "export function home() {}\n",
                ),
            ],
            &[
                (
                    "packages/kit/package.json",
                    "{\"name\":\"kit\",\"version\":\"1.0.0\",\"exports\":{\"./*-icon\":\"./src/icons/*-icon.ts\"}}",
                ),
                (
                    "packages/kit/src/icons/home-icon.ts",
                    "export function home() {}\n",
                ),
            ],
            "packages/kit/src/home-icon.ts",
            &[
                "before packages/app/user.ts#go calls packages/kit/src/home-icon.ts#home",
                "before packages/kit/src/own.ts#go calls packages/kit/src/home-icon.ts#home",
            ],
            (GapReason::NamesUnread, "packages/kit/package.json"),
        ),
    ];
    for (before, after, gone, expected, (reason, at)) in rows {
        let checkout = Checkout::of(before);
        checkout.commit();
        checkout.remove(gone);
        for (name, text) in after {
            checkout.write(name, text);
        }
        let answer = checkout.impact("HEAD", &View::Working, WIDE);
        let mut told = consumers(&answer);
        assert!(
            told.iter().all(|one| !one.starts_with("broken")),
            "{told:?}"
        );
        told.retain(|one| one.contains(" calls "));
        told.sort();
        assert_eq!(told, expected);
        let is_it = |gap: &Gap| gap.reason == reason && gap.path == Some(path(at));
        assert!(answer.gaps().iter().any(is_it), "{:?}", answer.gaps());
    }
}
