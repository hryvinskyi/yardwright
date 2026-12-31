//! What a change reaches, between two views of one checkout.

use std::collections::BTreeSet;

use yw_code_graph::{Limits, View};
use yw_code_model::gaps::{Gap, GapReason, StopReason};

use crate::support::{Checkout, changes, consumers, gaps, path};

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
    let rows: [LeftOpen<'_>; 2] = [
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
    are_left_open(&rows);
}

/// The files before a change and those that it writes, the one that it takes away first, the calls
/// that are told, and the gap that says why none of them is surely broken.
type LeftOpen<'t> = (
    &'t [(&'t str, &'t str)],
    &'t [(&'t str, &'t str)],
    &'t str,
    &'t [&'t str],
    (GapReason, &'t str),
);

/// Asks all the rows before it compares, so that each one that is wrong is seen.
#[track_caller]
fn are_left_open(rows: &[LeftOpen<'_>]) {
    let told = rows.iter().map(|(before, after, gone, _, (reason, at))| {
        let checkout = Checkout::of(before);
        checkout.commit();
        checkout.remove(gone);
        for (name, text) in *after {
            checkout.write(name, text);
        }
        let answer = checkout.impact("HEAD", &View::Working, WIDE);
        let mut told = consumers(&answer);
        told.retain(|one| one.starts_with("broken") || one.contains(" calls "));
        told.sort();
        let is_it = |gap: &Gap| gap.reason == *reason && gap.path == Some(path(at));
        (*at, told, answer.gaps().iter().any(is_it))
    });
    let expected = rows.iter().map(|(_, _, _, calls, (_, at))| {
        let calls = calls.iter().map(|one| (*one).to_owned());
        (*at, calls.collect::<Vec<_>>(), true)
    });
    assert_eq!(told.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
}

#[test]
fn a_use_is_not_broken_where_a_manifest_on_its_way_cannot_be_read() {
    let workspace = [
        ("Cargo.toml", "[workspace]\nmembers = [\"app\", \"kit\"]\n"),
        (
            "app/Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n\
             [dependencies]\nacme-kit = { path = \"../kit\" }\n",
        ),
        (
            "kit/Cargo.toml",
            "[package]\nname = \"acme-kit\"\nversion = \"0.1.0\"\n",
        ),
        (
            "app/src/lib.rs",
            "use acme_kit::send;\npub fn go() { send(); }\n",
        ),
        ("kit/src/lib.rs", "pub fn send() {}\n"),
    ];
    // The name is passed on from where it was, so that only a manifest keeps it from being found.
    let moved = |manifest| {
        [
            ("kit/src/lib.rs", "mod queue;\npub use queue::send;\n"),
            ("kit/src/queue.rs", "pub fn send() {}\n"),
            (manifest, "[package\nname = \"acme\"\n"),
        ]
    };
    let sent = ["before app/src/lib.rs#go calls kit/src/lib.rs#send"];
    let (of_kit, of_app) = (moved("kit/Cargo.toml"), moved("app/Cargo.toml"));
    let at = "kit/src/lib.rs";
    let unread = |manifest| (GapReason::GrammarError, manifest);

    let post = "export function post() {}\n";
    let aliased: LeftOpen<'_> = (
        &[
            (
                "package.json",
                "{\"name\":\"top\",\"workspaces\":[\"packages/*\"]}",
            ),
            (
                "tsconfig.base.json",
                "{\"compilerOptions\":{\"paths\":{\"@/*\":[\"./packages/app/src/*\"]}}}",
            ),
            (
                "packages/app/package.json",
                "{\"name\":\"app\",\"version\":\"1.0.0\"}",
            ),
            (
                "packages/app/tsconfig.json",
                "{\"extends\":\"../../tsconfig.base.json\"}",
            ),
            (
                "packages/app/src/relay.ts",
                "import { post } from \"@/mail\";\nexport function go() { post(); }\n",
            ),
            ("packages/app/src/mail.ts", post),
        ],
        &[
            ("tsconfig.base.json", "{\"compilerOptions\":{\"paths\":"),
            ("packages/app/src/new/mail.ts", post),
        ],
        "packages/app/src/mail.ts",
        &["before packages/app/src/relay.ts#go calls packages/app/src/mail.ts#post"],
        (GapReason::GrammarError, "tsconfig.base.json"),
    );
    are_left_open(&[
        (&workspace, &of_kit, at, &sent, unread("kit/Cargo.toml")),
        (&workspace, &of_app, at, &sent, unread("app/Cargo.toml")),
        aliased,
    ]);
}

/// A text with so much behind it that the file is not read.
fn large(text: &str) -> String {
    format!("{text}{}", " ".repeat(2 * 1024 * 1024))
}

const QUEUE_USER: (&str, &str) = (
    "src/user.rs",
    "use crate::queue::Queue;\npub fn go(q: &Queue) { q.run(); }\n",
);
const QUEUE_LIB: (&str, &str) = ("src/lib.rs", "mod queue;\nmod user;\nmod ways;\n");
const QUEUE_BLOCK: &str = "impl Queue { pub fn run(&self) {} }\n";

#[test]
fn a_use_is_not_broken_where_a_block_may_stand_in_a_file_that_was_not_read() {
    let queue = format!("pub struct Queue;\n{QUEUE_BLOCK}");
    let blocks = large(&format!("use crate::queue::Queue;\n{QUEUE_BLOCK}"));
    let others = large("use crate::queue::Queue;\n");
    let before = |ways| {
        [
            CARGO,
            QUEUE_LIB,
            QUEUE_USER,
            ("src/queue.rs", queue.as_str()),
            ("src/ways.rs", ways),
        ]
    };
    let after = [
        ("src/queue.rs", "pub struct Queue;\n"),
        ("src/ways.rs", blocks.as_str()),
    ];
    let calls = ["before src/user.rs#go calls src/queue.rs#Queue::run"];
    let gap = (GapReason::FileTooLarge, "src/ways.rs");
    // Of the second one neither state knows more than that it is too large.
    let (read, unread) = (before(""), before(&others));
    are_left_open(&[
        (&read, &after, "src/queue.rs", &calls, gap),
        (&unread, &after, "src/queue.rs", &calls, gap),
    ]);
}

/// The calls that are told of a change of the working tree, and each gap of one reason.
fn calls_and_doubts(
    checkout: &Checkout,
    reason: GapReason,
    told: fn(&str) -> String,
) -> (Vec<String>, BTreeSet<String>) {
    let answer = checkout.impact("HEAD", &View::Working, WIDE);
    let mut calls = consumers(&answer);
    calls.retain(|one| one.contains(" calls "));
    calls.sort();
    let reason = format!("{reason:?} ");
    let doubts = gaps(&answer);
    let doubts = doubts.iter().filter_map(|one| one.strip_prefix(&reason));
    (calls, doubts.map(told).collect())
}

#[test]
fn a_member_is_not_surely_gone_when_an_attribute_that_may_give_it_stands_at_the_type_now() {
    let user = "use crate::queue::{Before, Blocked, Copied, Made, Marked, Other, Plain};\n\
                pub fn copied(q: &Copied) { q.clone(); Copied::default(); }\n\
                pub fn made(q: &Made) { q.run(); }\n\
                pub fn marked(q: &Marked) { q.run(); }\n\
                pub fn blocked(q: &Blocked) { q.run(); }\n\
                pub fn before(q: &Before) { q.run(); }\n\
                pub fn other(q: &Other) { q.run(); }\n\
                pub fn plain(q: &Plain) { q.run(); }\n";
    let mut queue = "pub struct Copied;\n\
                     impl Clone for Copied { fn clone(&self) -> Self { Copied } }\n\
                     impl Default for Copied { fn default() -> Self { Copied } }\n\
                     #[derive(acme::Run)] pub struct Before;\n"
        .to_owned();
    for name in ["Made", "Marked", "Blocked", "Other", "Plain"] {
        queue.push_str(&format!("pub struct {name};\n"));
    }
    for name in ["Before", "Made", "Marked", "Blocked", "Other", "Plain"] {
        let block = format!("impl {name} {{ pub fn stay(&self) {{}} pub fn run(&self) {{}} }}\n");
        queue.push_str(&block);
    }
    let checkout = Checkout::of(&[
        CARGO,
        ("src/lib.rs", "mod queue;\nmod user;\n"),
        ("src/queue.rs", &queue),
        ("src/user.rs", user),
    ]);
    checkout.commit();
    // What the language itself derives gives the members of its trait and no others, and `must_use`
    // gives none. The attribute of `Before` stood there when it had the member in its text.
    let now = "#[derive(Clone, Default)] pub struct Copied;\n\
               #[derive(acme::Run)] pub struct Made;\n\
               #[acme::run] pub struct Marked;\n\
               #[acme::run] impl Blocked { pub fn stay(&self) {} }\n\
               pub struct Blocked;\n\
               #[derive(acme::Run)] pub struct Before;\n\
               #[derive(Clone)] pub struct Other;\n\
               #[must_use] pub struct Plain;\n";
    checkout.write("src/queue.rs", now);
    let (calls, attributes) = calls_and_doubts(&checkout, GapReason::MacroCall, str::to_owned);
    assert_eq!(
        calls,
        [
            "before src/user.rs#blocked calls src/queue.rs#Blocked::run",
            "before src/user.rs#copied calls src/queue.rs#<Copied as Clone>::clone",
            "before src/user.rs#copied calls src/queue.rs#<Copied as Default>::default",
            "before src/user.rs#made calls src/queue.rs#Made::run",
            "before src/user.rs#marked calls src/queue.rs#Marked::run",
            "broken before src/user.rs#before calls src/queue.rs#Before::run",
            "broken before src/user.rs#other calls src/queue.rs#Other::run",
            "broken before src/user.rs#plain calls src/queue.rs#Plain::run",
        ]
    );
    let lines = [1, 2, 3, 4].map(|line| format!("src/queue.rs:{line}"));
    assert_eq!(attributes, lines.into());
}

#[test]
fn a_member_is_not_surely_gone_when_a_changed_file_puts_it_into_the_class_from_outside() {
    let class = |members: &[&str]| {
        let members = members.iter().map(|name| format!(" {name}(): void {{}}"));
        format!("export class Queue {{{} }}\n", members.collect::<String>())
    };
    let python = |members: &[&str]| {
        let members = members.iter();
        let members = members.map(|name| format!("    def {name}(self):\n        pass\n"));
        format!("class Queue:\n{}", members.collect::<String>())
    };
    let calls = |line: fn(&str) -> String, members: &[&str]| {
        let lines = members.iter().map(|name| line(name));
        lines.collect::<String>()
    };
    let in_script = ["typed", "assigned", "given", "used"];
    let in_python = ["assigned", "given", "late", "used"];
    let checkout = Checkout::of(&[
        (
            "queue.ts",
            &class(&["stay", "typed", "assigned", "given", "used"]),
        ),
        (
            "use.ts",
            &format!(
                "import {{ Queue }} from \"./queue\";\n{}",
                calls(
                    |name| format!("export function {name}(q: Queue) {{ q.{name}(); }}\n"),
                    &in_script
                )
            ),
        ),
        ("kit/__init__.py", ""),
        (
            "kit/queue.py",
            &python(&["stay", "assigned", "given", "late", "used"]),
        ),
        (
            "kit/use.py",
            &format!(
                "from .queue import Queue\n{}",
                calls(
                    |name| format!("def {name}(q: Queue):\n    q.{name}()\n"),
                    &in_python
                )
            ),
        ),
    ]);
    checkout.commit();
    checkout.write("queue.ts", &class(&["stay"]));
    // A file that only uses a member puts nothing into the class.
    checkout.write(
        "ways.ts",
        "import { Queue } from \"./queue\";\n\
         declare module \"./queue\" { interface Queue { typed(): void } }\n\
         function own() {}\n\
         Queue.prototype.assigned = function () {};\n\
         Queue.prototype.given = own;\n\
         export function again(q: Queue) { q.used(); }\n",
    );
    let late = format!(
        "{}def own(self):\n    pass\nQueue.late = own\n",
        python(&["stay"])
    );
    checkout.write("kit/queue.py", &late);
    checkout.write(
        "kit/ways.py",
        "from .queue import Queue\n\
         def own(self):\n    pass\n\
         Queue.assigned = own\n\
         setattr(Queue, \"given\", own)\n\
         def again(q: Queue):\n    q.used()\n",
    );
    // A name that no reference covers has no line.
    let file = |one: &str| one.split(':').next().unwrap().to_owned();
    let (mut calls, files) = calls_and_doubts(&checkout, GapReason::DynamicRegistration, file);
    calls.retain(|one| one.contains("use."));
    assert_eq!(
        calls,
        [
            "before kit/use.py#assigned calls kit/queue.py#Queue::assigned",
            "before kit/use.py#given calls kit/queue.py#Queue::given",
            "before kit/use.py#late calls kit/queue.py#Queue::late",
            "before use.ts#assigned calls queue.ts#Queue::assigned",
            "before use.ts#given calls queue.ts#Queue::given",
            "before use.ts#typed calls queue.ts#Queue::typed",
            "broken before kit/use.py#used calls kit/queue.py#Queue::used",
            "broken before use.ts#used calls queue.ts#Queue::used",
        ]
    );
    let expected = ["kit/queue.py", "kit/ways.py", "ways.ts"];
    assert_eq!(files, expected.map(str::to_owned).into());
}

#[test]
fn a_definition_has_changed_when_an_import_leads_its_names_elsewhere() {
    let state = |at: &str, namespace: &str, module: &str| {
        [
            (
                "f.ts",
                format!(
                    "import {{ go, T }} from \"./{at}\";\nexport function f(x: T): void {{ go(); }}\n"
                ),
            ),
            (
                "on.ts",
                format!(
                    "export namespace Far {{ export class At {{}} export class Bt {{}} }}\n\
                     export namespace On {{ import At = Far.{namespace}; \
                     export function n(a: At): void {{}} }}\n\
                     export function m(x: any) {{ On.n(x); }}\n"
                ),
            ),
            (
                "src/lib.rs",
                format!(
                    "mod one;\nmod two;\nmod user;\nmod yard;\n\
                     pub mod pen {{ use crate::{module}::Crate; pub fn keep(c: Crate) {{}} }}\n"
                ),
            ),
            (
                "src/yard.rs",
                format!("use crate::{module}::Crate;\npub fn take(c: Crate) {{}}\n"),
            ),
        ]
    };
    let types = "export function go() {}\nexport class T {}\n";
    let checkout = Checkout::of(&[
        CARGO,
        ("a.ts", types),
        ("b.ts", types),
        (
            "g.ts",
            "import { f } from \"./f\";\nexport function g(x: any) { f(x); }\n",
        ),
        ("src/one.rs", "pub struct Crate;\n"),
        ("src/two.rs", "pub struct Crate;\n"),
        (
            "src/user.rs",
            "use crate::one::Crate;\npub fn go(c: Crate, d: Crate) {\n    \
             crate::pen::keep(c);\n    crate::yard::take(d);\n}\n",
        ),
    ]);
    for (name, text) in state("a", "At", "one") {
        checkout.write(name, &text);
    }
    checkout.commit();
    for (name, text) in state("b", "Bt", "two") {
        checkout.write(name, &text);
    }
    let answer = checkout.impact("HEAD", &View::Working, WIDE);
    let mut calls = consumers(&answer);
    calls.retain(|one| one.contains(" calls "));
    calls.sort();
    assert_eq!(
        (changes(&answer), calls),
        (
            [
                "signature changed f.ts#f -> f.ts#f",
                "signature changed on.ts#On::n -> on.ts#On::n",
                "signature changed src/lib.rs#pen::keep -> src/lib.rs#pen::keep",
                "signature changed src/yard.rs#take -> src/yard.rs#take",
            ]
            .map(str::to_owned)
            .to_vec(),
            [
                "before g.ts#g calls f.ts#f",
                "before on.ts#m calls on.ts#On::n",
                "before src/user.rs#go calls src/lib.rs#pen::keep",
                "before src/user.rs#go calls src/yard.rs#take",
            ]
            .map(str::to_owned)
            .to_vec(),
        )
    );
}

#[test]
fn a_file_that_is_as_it_was_and_too_large_to_be_read_keeps_no_use_open() {
    let queue = format!("pub struct Queue;\n{QUEUE_BLOCK}");
    let checkout = Checkout::of(&[
        CARGO,
        QUEUE_LIB,
        QUEUE_USER,
        ("src/queue.rs", &queue),
        ("src/ways.rs", &large("use crate::queue::Queue;\n")),
    ]);
    checkout.commit();
    checkout.write("src/queue.rs", "pub struct Queue;\n");
    let mut told = consumers(&checkout.impact("HEAD", &View::Working, WIDE));
    told.retain(|one| one.contains(" calls "));
    assert_eq!(
        told,
        ["broken before src/user.rs#go calls src/queue.rs#Queue::run"]
    );
}

#[cfg(unix)]
#[test]
fn a_use_is_not_broken_where_a_directory_that_may_not_be_opened_may_hold_what_it_names() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    use yw_code_graph::Asking;

    let api = "<?php\nfunction send() {}\n";
    let checkout = Checkout::of(&[
        ("api.php", api),
        ("user.php", "<?php\nfunction run() { send(); }\n"),
    ]);
    checkout.commit();
    checkout.remove("api.php");
    // Git does not know the new file, so that only its directory can be named. Files with such an ending
    // hold no code, and a directory is none of them.
    checkout.write("fresh.sql/api.php", api);
    let fresh = checkout.root.join("fresh.sql");
    set_permissions(&fresh, Permissions::from_mode(0o000)).unwrap();
    let asking = Asking::default();
    let answer = checkout.graph.impact("HEAD", &View::Working, &asking);
    // A directory that nobody may open could not be deleted after the test.
    set_permissions(&fresh, Permissions::from_mode(0o755)).unwrap();
    let answer = answer.unwrap();
    assert_eq!(
        (consumers(&answer), gaps(&answer)),
        (
            vec!["before user.php#run calls api.php#send".to_owned()],
            vec!["GrammarError fresh.sql".to_owned()]
        )
    );
}

#[test]
fn a_use_is_not_broken_where_the_file_that_it_names_now_is_too_large_to_be_read() {
    let home = "export function home() {}\n";
    let large_home = large(home);
    let large_mail =
        large("<?php\nnamespace Shop\\Post;\nclass Mail { public static function post() {} }\n");
    let by_its_place: LeftOpen<'_> = (
        &[
            ("home.ts", home),
            (
                "user.ts",
                "import { home } from \"./home\";\nexport function go() { home(); }\n",
            ),
        ],
        &[
            ("big/index.ts", &large_home),
            (
                "user.ts",
                "import { home } from \"./big\";\nexport function go() { home(); }\n",
            ),
        ],
        "home.ts",
        &["before user.ts#go calls home.ts#home"],
        (GapReason::FileTooLarge, "big/index.ts"),
    );
    // The manifest says in which file a class of this name stands.
    let by_its_manifest: LeftOpen<'_> = (
        &[
            (
                "composer.json",
                "{\"name\":\"acme/shop\",\"autoload\":{\"psr-4\":{\"Shop\\\\\":\"src/\"}}}",
            ),
            (
                "src/Mail.php",
                "<?php\nnamespace Shop;\nclass Mail { public static function post() {} }\n",
            ),
            (
                "src/User.php",
                "<?php\nnamespace Shop;\nuse Shop\\Mail;\n\
                 class User { function go() { Mail::post(); } }\n",
            ),
        ],
        &[
            ("src/Post/Mail.php", &large_mail),
            (
                "src/User.php",
                "<?php\nnamespace Shop;\nuse Shop\\Post\\Mail;\n\
                 class User { function go() { Mail::post(); } }\n",
            ),
        ],
        "src/Mail.php",
        &["before src/User.php#User::go calls src/Mail.php#Mail::post"],
        (GapReason::FileTooLarge, "src/Post/Mail.php"),
    );
    // What the use names was read, and the type that it leads to by way of others was not.
    let base = "export class Base { start() {} }\n";
    let large_base = large(base);
    let [queue, shop] = [
        "export class Queue extends Base { go() { this.start(); } }",
        "export class Shop { base: Base; }",
    ]
    .map(|text| {
        let from = |module: &str| format!("import {{ Base }} from \"{module}\";\n{text}\n");
        (from("./base"), from("./big"))
    });
    let by_a_type: LeftOpen<'_> = (
        &[
            ("base.ts", base),
            ("queue.ts", &queue.0),
            ("shop.ts", &shop.0),
            (
                "user.ts",
                "import { Queue } from \"./queue\";\nimport { Shop } from \"./shop\";\n\
                 export function inherited(q: Queue) { q.start(); }\n\
                 export function kept(s: Shop) { s.base.start(); }\n",
            ),
        ],
        &[
            ("big.ts", &large_base),
            ("queue.ts", &queue.1),
            ("shop.ts", &shop.1),
        ],
        "base.ts",
        &[
            "before queue.ts#Queue::go calls base.ts#Base::start",
            "before user.ts#inherited calls base.ts#Base::start",
            "before user.ts#kept calls base.ts#Base::start",
        ],
        (GapReason::FileTooLarge, "big.ts"),
    );
    are_left_open(&[by_its_place, by_its_manifest, by_a_type]);
}
