//! What the adapter of Rust states of a file.
#![cfg(test)]

#[path = "support/facts.rs"]
mod support;

use std::cell::Cell;
use std::collections::BTreeSet;

use support::{
    Unlimited, declared, facts_of, facts_within, gaps, leads, module, offset, path, references_at,
    target, term,
};
use yw_code_engine::Engine;
use yw_code_languages::{Languages, ManifestFiles};
use yw_code_model::facts::{
    Condition, DeclarationKind, FileModule, MOST_FACTS, ReferenceRole, SupertypeRole, Visibility,
};
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::names::Ecosystem;
use yw_code_model::reader::{Budget, GraphReader};
use yw_code_model::terms::Term;

/// Where the first reference at a name leads.
fn leads_from(file: &str, text: &str, mark: &str) -> String {
    let facts = facts_of(file, text.as_bytes());
    let found = references_at(&facts, text, mark);
    let first = found
        .first()
        .unwrap_or_else(|| panic!("no reference at {mark} in {text}"));
    target(&first.target)
}

/// The type of a local variable where its name stands.
fn local(text: &str, mark: &str) -> String {
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let at = offset(text, mark);
    let found = facts
        .locals
        .iter()
        .find(|local| local.site.span.start == at)
        .unwrap_or_else(|| panic!("no local at {mark} in {text}"));
    term(&found.term)
}

fn conditions(own: &[Condition]) -> Vec<&str> {
    own.iter().map(Condition::as_str).collect()
}

#[test]
fn a_file_is_the_module_its_path_says_and_finds_its_children_beside_it() {
    let text = "mod leaf; mod inner { mod deep; }";
    let beside: [(&str, &str, &[&str]); 11] = [
        ("src/lib.rs", "src", &["src/"]),
        ("src/main.rs", "src", &["src/"]),
        ("src/a.rs", "src/a", &["src/a/"]),
        ("src/a/mod.rs", "src/a", &["src/a/"]),
        // Each of these is a program of its own, so its modules stand beside it.
        (
            "crates/app/tests/smoke.rs",
            "crates/app/tests/smoke",
            &["crates/app/tests/"],
        ),
        ("crates/app/build.rs", "crates/app/build", &["crates/app/"]),
        ("src/bin/tool.rs", "src/bin/tool", &["src/bin/"]),
        // Below `src` each of these is such a program of a package that stands there, or a module.
        (
            "src/tests/smoke.rs",
            "src/tests/smoke",
            &["src/tests/", "src/tests/smoke/"],
        ),
        (
            "src/examples/show.rs",
            "src/examples/show",
            &["src/examples/", "src/examples/show/"],
        ),
        (
            "src/benches/speed.rs",
            "src/benches/speed",
            &["src/benches/", "src/benches/speed/"],
        ),
        (
            "src/mail/build.rs",
            "src/mail/build",
            &["src/mail/", "src/mail/build/"],
        ),
    ];
    for (file, own, places) in beside {
        let facts = facts_of(file, text.as_bytes());
        let FileModule::Tree(segments) = &facts.module else {
            panic!("{file} is a namespace");
        };
        assert_eq!(segments.join("/"), own, "{file}");
        let told: Vec<String> = facts
            .children
            .iter()
            .map(|one| module(&one.module))
            .collect();
        let children = ["leaf", "inner/deep"].iter();
        let children: Vec<String> = children
            .flat_map(|child| places.iter().map(move |place| format!("{place}{child}")))
            .collect();
        assert_eq!(told, children, "{file}");
    }
}

const MAIL: &str = "[package]\nname = \"mail\"\nversion = \"0.1.0\"\n";

/// Where the call of a function leads in a repository of these files: each target with how sure it
/// is, or else the reasons why there is none.
fn called_in(files: &[(&str, &str)], from: &str, call: &str) -> Vec<String> {
    let languages = Languages::standard();
    let reader = languages
        .manifests()
        .find(|reader| reader.ecosystem() == Ecosystem::cargo())
        .expect("a reader");
    let mut manifests = ManifestFiles::new(files.iter().map(|(file, _)| path(file)));
    let mut facts = Vec::new();
    for (file, text) in files {
        if reader.reads(path(file).file_name()) {
            manifests.add(path(file), text.as_bytes().to_vec());
        } else {
            facts.push((path(file), facts_of(file, text.as_bytes())));
        }
    }
    let graph = MemoryGraph::of(facts).unwrap();
    let graph = graph.with_packages(reader.packages(&manifests).packages);

    let (_, text) = files.iter().find(|(file, _)| *file == from).unwrap();
    let place = graph.reference_at(&path(from), offset(text, call));
    let engine = Engine::new(&graph, &Unlimited);
    let resolution = engine.target_of(place.unwrap().unwrap().id()).unwrap();
    if resolution.targets.is_empty() {
        let reasons = resolution.gaps.iter();
        return reasons.map(|gap| format!("{:?}", gap.reason)).collect();
    }
    let targets = resolution.targets.iter().map(|target| {
        let declared = graph.declaration(target.symbol).unwrap().unwrap();
        format!("{:?} {}", target.confidence, declared.file.path)
    });
    targets.collect()
}

#[test]
fn a_test_of_a_package_that_stands_below_src_is_a_program_of_its_own() {
    let program = [
        ("src/mail/Cargo.toml", MAIL),
        ("src/mail/src/lib.rs", ""),
        (
            "src/mail/tests/smoke.rs",
            "mod common; fn runs() { common::help(); }",
        ),
        ("src/mail/tests/common/mod.rs", "pub fn help() {}"),
    ];
    assert_eq!(
        called_in(&program, "src/mail/tests/smoke.rs", "help"),
        ["Proven src/mail/tests/common/mod.rs"]
    );
}

#[test]
fn a_build_script_is_a_program_of_its_own_wherever_its_package_stands() {
    let text = "mod gen; fn own() {} fn main() { gen::write_it(); crate::own(); }";
    for place in ["", "src/mail/"] {
        let [manifest, script, made] =
            ["Cargo.toml", "build.rs", "gen.rs"].map(|file| format!("{place}{file}"));
        let files = [
            (manifest.as_str(), MAIL),
            (script.as_str(), text),
            (made.as_str(), "pub fn write_it() {}"),
        ];
        let led = ["write_it", "own@2"].map(|call| called_in(&files, &script, call));
        let expected = [&made, &script].map(|file| vec![format!("Proven {file}")]);
        assert_eq!(led, expected, "{script}");
    }
}

/// A manifest, the other files, the one that asks, and where it is led.
type Counted<'t> = (String, &'t [(&'t str, &'t str)], &'t str, &'t [&'t str]);

#[test]
fn a_name_is_counted_from_the_program_that_takes_the_file_in() {
    let manifest = |entries: &str| format!("{MAIL}{entries}");
    let library = "[lib]\npath = \"lib.rs\"\n";
    let tool = "[[bin]]\nname = \"tool\"\npath = \"tool.rs\"\n";
    let asks = "fn own() {} pub fn go() { crate::own(); }";
    let holds = "mod helper; fn own() {}";
    let cases: [Counted; 15] = [
        // A script or a program beside a library is not of it.
        (
            manifest(library),
            &[("lib.rs", "fn own() {}"), ("build.rs", asks)],
            "build.rs",
            &["Proven build.rs"],
        ),
        (
            manifest(&format!("{library}{tool}")),
            &[("lib.rs", "fn own() {}"), ("tool.rs", asks)],
            "tool.rs",
            &["Proven tool.rs"],
        ),
        // A module beside them is of the one that declares it, or of both.
        (
            manifest(""),
            &[("build.rs", holds), ("helper.rs", asks)],
            "helper.rs",
            &["Proven build.rs"],
        ),
        (
            manifest(library),
            &[
                ("lib.rs", "fn own() {}"),
                ("build.rs", holds),
                ("helper.rs", asks),
            ],
            "helper.rs",
            &["Proven build.rs"],
        ),
        (
            manifest(library),
            &[
                ("lib.rs", holds),
                ("build.rs", "fn own() {}"),
                ("helper.rs", asks),
            ],
            "helper.rs",
            &["Proven lib.rs"],
        ),
        (
            manifest(library),
            &[("lib.rs", holds), ("build.rs", holds), ("helper.rs", asks)],
            "helper.rs",
            &["Possible build.rs", "Possible lib.rs"],
        ),
        (
            manifest(tool),
            &[("tool.rs", holds), ("helper.rs", asks)],
            "helper.rs",
            &["Proven tool.rs"],
        ),
        // A file among tests is a program, and a module besides when another one declares it.
        (
            manifest(""),
            &[("tests/smoke.rs", "fn own() {}"), ("tests/helper.rs", asks)],
            "tests/helper.rs",
            &["Proven tests/helper.rs"],
        ),
        (
            manifest(""),
            &[
                ("tests/other.rs", "fn own() {}"),
                ("tests/smoke.rs", holds),
                ("tests/helper.rs", asks),
            ],
            "tests/helper.rs",
            &["Possible tests/helper.rs", "Possible tests/smoke.rs"],
        ),
        (
            manifest(""),
            &[
                ("tests/smoke.rs", holds),
                ("tests/helper.rs", "pub fn go() { crate::own(); }"),
            ],
            "tests/helper.rs",
            &["Proven tests/smoke.rs"],
        ),
        // A program may be called like the directory of the tests.
        (
            manifest("[[test]]\nname = \"tests\"\npath = \"tests.rs\"\n"),
            &[("tests.rs", "fn own() {}"), ("tests/helper.rs", asks)],
            "tests/helper.rs",
            &["Proven tests/helper.rs"],
        ),
        // A module of one name in both is another one in each.
        (
            manifest(""),
            &[
                ("tests/smoke.rs", "mod helper; mod deep { pub fn own() {} }"),
                (
                    "tests/helper.rs",
                    "mod deep { pub fn own() {} } pub fn go() { crate::deep::own(); }",
                ),
            ],
            "tests/helper.rs",
            &["Possible tests/helper.rs", "Possible tests/smoke.rs"],
        ),
        // The files of the library are of it, whatever stands beside their directory.
        (
            manifest(""),
            &[
                ("src/lib.rs", "mod helper; fn own() {}"),
                ("src/helper.rs", asks),
                ("build.rs", "fn own() {}"),
            ],
            "src/helper.rs",
            &["Proven src/lib.rs"],
        ),
        // What the other one of a library and a program keeps to itself is not seen.
        (
            manifest(""),
            &[
                ("src/lib.rs", "mod helper;"),
                ("src/main.rs", "fn own() {}"),
                ("src/helper.rs", "pub fn go() { crate::own(); }"),
            ],
            "src/helper.rs",
            &["UnresolvedName"],
        ),
        (
            manifest(""),
            &[
                ("src/lib.rs", "fn own() {}"),
                ("src/main.rs", "mod helper;"),
                ("src/helper.rs", "pub fn go() { crate::own(); }"),
            ],
            "src/helper.rs",
            &["UnresolvedName"],
        ),
    ];
    let mut wrong = Vec::new();
    for (manifest, others, from, expected) in &cases {
        let mut files = vec![("Cargo.toml", manifest.as_str())];
        files.extend(*others);
        let (_, text) = others.iter().find(|(file, _)| file == from).unwrap();
        let nth = text.matches("own").count();
        let mut led = called_in(&files, from, &format!("own@{nth}"));
        led.sort();
        if led != *expected {
            wrong.push(format!(
                "{from} leads to {led:?}, not {expected:?}: {others:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_file_in_a_directory_tests_deep_below_src_is_a_module_of_the_package_around_it() {
    let module = [
        ("Cargo.toml", MAIL),
        ("src/lib.rs", "mod mail;"),
        ("src/mail/mod.rs", "mod tests;"),
        ("src/mail/tests/mod.rs", "mod smoke; fn close() {}"),
        (
            "src/mail/tests/smoke.rs",
            "mod common; fn runs() { common::help(); super::close(); }",
        ),
        ("src/mail/tests/smoke/common.rs", "pub fn help() {}"),
    ];
    let led = ["help", "close"].map(|call| called_in(&module, "src/mail/tests/smoke.rs", call));
    assert_eq!(
        led,
        [
            ["Proven src/mail/tests/smoke/common.rs"],
            ["Proven src/mail/tests/mod.rs"]
        ]
    );
}

#[test]
fn a_file_that_may_be_a_program_or_a_module_finds_what_it_declares_at_either_place() {
    let smoke = "src/mail/tests/smoke.rs";
    let (as_program, as_module) = ("src/mail/tests/common.rs", "src/mail/tests/smoke/common.rs");
    let plain = "mod common; fn runs() { common::help(); }";
    let switched = "#[cfg(unix)] mod common; fn runs() { common::help(); }";
    let whole = "mod common; use common::help; fn runs() { help(); }";
    let cases: [(&str, &[&str], &[&str]); 7] = [
        (plain, &[as_program], &["Proven src/mail/tests/common.rs"]),
        (whole, &[as_program], &["Proven src/mail/tests/common.rs"]),
        (
            whole,
            &[as_module],
            &["Proven src/mail/tests/smoke/common.rs"],
        ),
        // The condition of the declaration holds for the file wherever it stands.
        (
            switched,
            &[as_program],
            &["Possible src/mail/tests/common.rs"],
        ),
        (
            switched,
            &[as_module],
            &["Possible src/mail/tests/smoke/common.rs"],
        ),
        (
            plain,
            &[as_program, as_module],
            &[
                "Possible src/mail/tests/common.rs",
                "Possible src/mail/tests/smoke/common.rs",
            ],
        ),
        (plain, &[], &["UnresolvedName"]),
    ];
    let mut wrong = Vec::new();
    for (text, others, expected) in cases {
        let mut files = vec![("src/mail/Cargo.toml", MAIL), (smoke, text)];
        files.extend(others.iter().map(|file| (*file, "pub fn help() {}")));
        let mut led = called_in(&files, smoke, "help()");
        led.sort();
        if led != expected {
            wrong.push(format!("{led:?}, not {expected:?}: {text}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_name_leads_where_the_rules_of_the_language_take_it() {
    let glob = "mod a; use a::*; fn f() { go(); Some(1); }";
    let parent =
        "mod a; use a::send; fn run() {} mod tests { use super::*; fn t() { send(); run(); } }";
    let nested = "mod a; fn f() { use a::send; send(); } fn g() { send(); }";
    let builds = "mod a; mod b; #[cfg(unix)] use a::send; #[cfg(windows)] use b::send; \
                  fn f() { send(); }";
    let half = "mod a; #[cfg(unix)] use a::send; #[cfg(windows)] fn send() {} fn f() { send(); }";
    let shape = "enum Shape { Dot } fn f() { use Shape::*; Dot; go(); }";
    let kinds = "mod send; fn send() {} fn f() { send(); send::now(); }";
    let cases = [
        (
            "src/lib.rs",
            "mod a; use a::send as deliver; fn f() { deliver(); }",
            "deliver@2",
            "import src/a#send",
        ),
        (
            "src/lib.rs",
            "mod a; pub use a::{self, b::send};",
            "send",
            "import src/a/b#send",
        ),
        (
            "src/c/mod.rs",
            "use super::a::{self, send}; fn f() { a::go(); }",
            "send",
            "import src/a#send",
        ),
        (
            "src/c/mod.rs",
            "use super::a::{self, send}; fn f() { a::go(); }",
            "go",
            "import src/a#go",
        ),
        ("src/c.rs", "fn f() { super::go(); }", "go", "import src#go"),
        (
            "src/c.rs",
            "fn go() {} fn f() { self::go(); }",
            "go@2",
            "file src/c#go",
        ),
        (
            "src/c.rs",
            "fn f() { crate::a::go(); }",
            "go",
            "import root:a#go",
        ),
        (
            "src/lib.rs",
            "fn f() { super::super::go(); }",
            "go",
            "nowhere (super::super::go)",
        ),
        (
            "src/lib.rs",
            "mod inner { pub fn go() {} } fn f() { inner::go(); }",
            "go@2",
            "file src/inner#go",
        ),
        (
            "src/lib.rs",
            "fn f() { post::send(); }",
            "send",
            "import abs:post#send",
        ),
        (
            "src/lib.rs",
            "mod post; fn f() { ::post::send(); }",
            "send",
            "import abs:post#send",
        ),
        (
            "src/lib.rs",
            "use log::log; fn f() { log(); }",
            "log@3",
            "import abs:log#log",
        ),
        (
            "src/lib.rs",
            "extern crate post as mail; fn f() { mail::send(); }",
            "send",
            "import abs:post#send",
        ),
        (
            "src/lib.rs",
            "use std::mem; fn f() { mem::take(); }",
            "take",
            "import std:mem#take",
        ),
        ("src/lib.rs", glob, "go", "glob src/a#go"),
        (
            "src/lib.rs",
            glob,
            "Some",
            "glob src/a#Some or 1:ambient std:prelude/v1#Some",
        ),
        ("src/lib.rs", parent, "send@2", "import src/a#send"),
        ("src/lib.rs", parent, "run@2", "file src#run"),
        ("src/lib.rs", nested, "send@2", "import src/a#send"),
        ("src/lib.rs", nested, "send@3", "file src#send"),
        (
            "src/lib.rs",
            builds,
            "send@3",
            "import src/a#send if unix or import src/b#send if windows",
        ),
        (
            "src/lib.rs",
            half,
            "send@3",
            "file src#send or import src/a#send if unix",
        ),
        ("src/lib.rs", shape, "Dot@2", "class src#Shape . Dot"),
        ("src/lib.rs", shape, "go", "file src#go"),
        ("src/lib.rs", kinds, "send@3", "file src#send"),
        ("src/lib.rs", kinds, "now", "import src/send#now"),
        (
            "src/lib.rs",
            "use x as y; use y as x; fn f() { x(); }",
            "x@3",
            "nowhere (x)",
        ),
        (
            "src/lib.rs",
            "macro_rules! twice { () => {} } fn f() { twice!(); }",
            "twice@2",
            "file src#twice",
        ),
        (
            "src/lib.rs",
            "fn f() { println!(); }",
            "println",
            "ambient std:#println",
        ),
        // A function of the name is no macro, and an import of it leaves that of the library in its place.
        (
            "src/lib.rs",
            "use support::write; fn f() { write!(); }",
            "write@2",
            "import abs:support#write or 1:ambient std:#write",
        ),
        (
            "src/lib.rs",
            "fn f() { fn inner() {} inner(); }",
            "inner@2",
            "file src#inner",
        ),
    ];
    for (file, text, mark, expected) in cases {
        assert_eq!(leads_from(file, text, mark), expected, "{mark} in {text}");
    }
}

#[test]
fn a_function_inside_another_is_never_taken_for_one_of_the_same_name_outside() {
    let text = "fn inner() {} fn f() { fn inner() {} inner(); }";
    assert_eq!(leads_from("src/lib.rs", text, "inner@3"), "nowhere (inner)");
    let facts = facts_of("src/lib.rs", text.as_bytes());
    assert_eq!(gaps(&facts, text), ["SeveralTargets inner"]);
}

#[test]
fn a_member_is_told_with_the_type_it_is_taken_of() {
    let text = "\
trait Port { const MOST: u8; fn send(&self); }
struct Client { port: Inner }
struct Pair(Client, u8);
impl Port for Client { const MOST: u8 = 1; fn send(&self) { self.port.go(); Self::MOST; } }
fn f<T: Port>(t: T, pair: Pair) {
    T::one();
    Port::two(&t);
    <Client as Port>::three();
    <crate::other::Client as Port>::four();
    <T as Port>::five();
    crate::other::Client::six();
    pair.0.seven();
    Vec::<u8>::eight();
    u8::nine();
    t.ten::<u8>();
}";
    for (mark, role, expected) in [
        ("port@2", ReferenceRole::Field, "this . port"),
        ("go", ReferenceRole::Call, "this.port . go"),
        ("MOST@3", ReferenceRole::Value, "class this . MOST"),
        ("one", ReferenceRole::Call, "class (T: src#Port) . one"),
        ("two", ReferenceRole::Call, "class src#Port . two"),
        (
            "three",
            ReferenceRole::Call,
            "class (src#Client as src#Port) . three",
        ),
        (
            "four",
            ReferenceRole::Call,
            "class (root:other#Client as src#Port) . four",
        ),
        ("five", ReferenceRole::Call, "class src#Port . five"),
        ("six", ReferenceRole::Call, "class root:other#Client . six"),
        ("0", ReferenceRole::Field, "src#Pair . 0"),
        ("seven", ReferenceRole::Call, "src#Pair.0 . seven"),
        (
            "eight",
            ReferenceRole::Call,
            "class std:prelude/v1#Vec<u8> . eight",
        ),
        ("nine", ReferenceRole::Call, "class u8 . nine"),
        ("ten", ReferenceRole::Call, "(T: src#Port) . ten"),
    ] {
        let facts = facts_of("src/lib.rs", text.as_bytes());
        let found = references_at(&facts, text, mark);
        let told: Vec<_> = found
            .iter()
            .map(|one| (one.role, target(&one.target)))
            .collect();
        assert_eq!(told, [(role, expected.to_owned())], "{mark}");
    }
}

#[test]
fn a_path_that_names_a_trait_beside_the_type_keeps_both_where_the_type_has_the_method_too() {
    let text = "trait Port { fn go(); } struct A; impl A { fn go() {} } impl Port for A { fn go() {} } \
                fn f() { <A as Port>::go(); }";
    let told = leads_from("src/lib.rs", text, "go@4");
    assert_eq!(told, "class (src#A as src#Port) . go");
}

#[test]
fn a_name_is_told_with_what_it_is_used_for() {
    let text = "\
mod a;
use a::Kind;
struct Bag { size: u8 }
trait Port: a::Base {}
impl Port for Bag {}
const MOST: u8 = 1;
fn each(run: fn()) {}
fn send() {}
fn f(bag: Bag) -> u8 {
    each(send);
    let kept = MOST;
    let size = bag.size;
    Bag { size };
    match kept { MOST => 1, Kind::Big => 2, _ => 3 };
    kept
}";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    for (mark, roles) in [
        ("Kind", &[ReferenceRole::Import][..]),
        ("Base", &[ReferenceRole::Supertype]),
        ("Port@2", &[ReferenceRole::Supertype]),
        ("Bag@2", &[ReferenceRole::Type]),
        ("Bag@3", &[ReferenceRole::Type]),
        ("each@2", &[ReferenceRole::Call]),
        ("send@2", &[ReferenceRole::Value]),
        ("MOST@2", &[ReferenceRole::Value]),
        ("size@3", &[ReferenceRole::Field]),
        ("Bag@4", &[ReferenceRole::Type]),
        ("size@4", &[ReferenceRole::Field]),
        ("MOST@3", &[ReferenceRole::Value]),
        ("Kind@2", &[ReferenceRole::Type]),
        ("Big", &[ReferenceRole::Value]),
        // A local variable is no reference.
        ("kept@2", &[]),
        ("kept@3", &[]),
    ] {
        let told: Vec<ReferenceRole> = references_at(&facts, text, mark)
            .iter()
            .map(|one| one.role)
            .collect();
        assert_eq!(told, roles, "{mark}");
    }
    let source = references_at(&facts, text, "each@2")[0].source;
    assert_eq!(source, Some(declared(&facts, "f").id));
}

#[test]
fn a_call_of_a_variable_names_nothing_that_is_declared() {
    let text = "fn send() {} fn f(send: fn()) { send(); }";
    assert_eq!(leads_from("src/lib.rs", text, "send@3"), "dynamic");
}

#[test]
fn every_kind_of_item_is_declared_with_what_holds_it() {
    let text = "\
pub(crate) struct Bag<T> { pub items: Vec<T>, size: u8 }
struct Pair(pub u8, u8);
union Bits { one: u8 }
pub enum Shape { Dot, Rect { side: u8 } }
pub trait Port { type Item; const MOST: u8; fn send(&self); }
impl<T> Bag<T> { pub fn new() -> Self { fn inner() {} } }
impl Port for Shape { type Item = u8; const MOST: u8 = 1; fn send(&self) {} }
type Alias = u8;
static NAME: u8 = 1;
macro_rules! twice { () => {} }
#[macro_export] macro_rules! thrice { () => {} }
mod inner { pub fn go() {} }
extern \"C\" { fn outside(); }
";
    use DeclarationKind::{
        Alias, Constant, Enum, Field, Function, Implementation, Method, Module, Trait, Type,
        Variant,
    };
    use Visibility::{Package, Private, Public};
    let expected = [
        ("Bag", Type, Package),
        ("Bag::items", Field, Public),
        ("Bag::size", Field, Private),
        ("Pair", Type, Private),
        ("Pair::0", Field, Public),
        ("Pair::1", Field, Private),
        ("Bits", Type, Private),
        ("Bits::one", Field, Private),
        ("Shape", Enum, Public),
        ("Shape::Dot", Variant, Public),
        ("Shape::Rect", Variant, Public),
        ("Shape::Rect::side", Field, Public),
        ("Port", Trait, Public),
        ("Port::Item", Alias, Public),
        ("Port::MOST", Constant, Public),
        ("Port::send", Method, Public),
        ("Bag", Implementation, Private),
        ("Bag::new", Method, Public),
        ("Bag::new::inner", Function, Private),
        ("<Shape as Port>", Implementation, Private),
        ("<Shape as Port>::Item", Alias, Public),
        ("<Shape as Port>::MOST", Constant, Public),
        ("<Shape as Port>::send", Method, Public),
        ("Alias", Alias, Private),
        ("NAME", Constant, Private),
        ("twice", Function, Private),
        ("thrice", Function, Public),
        ("inner", Module, Private),
        ("inner::go", Function, Public),
        ("outside", Function, Private),
    ];
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let told: Vec<_> = facts
        .declarations
        .iter()
        .map(|one| (facts.qualified(one.id).unwrap(), one.kind, one.visibility))
        .collect();
    let expected: Vec<_> = expected
        .iter()
        .map(|(name, kind, visibility)| ((*name).to_owned(), *kind, *visibility))
        .collect();
    assert_eq!(told, expected);
}

#[test]
fn a_function_that_the_compiler_calls_as_a_macro_is_stated_as_one() {
    let text = "macro_rules! by_rules { () => {} }\n\
                #[proc_macro] pub fn called(input: TokenStream) -> TokenStream { input }\n\
                #[proc_macro_attribute] pub fn above(a: T, b: T) -> TokenStream { b }\n\
                #[proc_macro_derive(Run, attributes(run))] pub fn derived(input: T) -> T { input }\n\
                #[inline] pub fn plain(input: TokenStream) -> TokenStream { input }";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let hidden = Term::unknown(GapReason::MacroCall, None);
    let told = facts.declarations.iter().map(|one| {
        let is_a_macro = one.kind == DeclarationKind::Function && one.result == hidden;
        (one.name.as_str(), is_a_macro)
    });
    assert_eq!(
        told.collect::<Vec<_>>(),
        [
            ("by_rules", true),
            ("called", true),
            ("above", true),
            ("derived", true),
            ("plain", false),
        ]
    );
}

#[test]
fn a_type_and_a_block_of_it_state_the_macros_that_may_give_them_members() {
    let rows: [(&str, &[(&str, bool)]); 11] = [
        (
            "#[derive(Clone, std::fmt::Debug)] struct Post;",
            &[("Clone", true), ("std::fmt::Debug", true)],
        ),
        (
            "use std::fmt::Debug; #[derive(Debug)] struct Post;",
            &[("Debug", true)],
        ),
        // A comment is no part of a path, whatever stands in it.
        (
            "#[derive(\n    Clone, // copies, and \"more\n    /* a, b) */ std::fmt::Debug,\n)] struct Post;",
            &[("Clone", true), ("std::fmt::Debug", true)],
        ),
        (
            "#[cfg_attr(unix, /* on it, only */ derive(Clone))] struct Post;",
            &[("Clone", true)],
        ),
        // Another package may give the macro of a name that the language has too.
        (
            "use acme::Debug; #[derive(Debug)] struct Post;",
            &[("Debug", false)],
        ),
        (
            "use acme::*; #[derive(Debug)] struct Post;",
            &[("Debug", false)],
        ),
        ("#[derive(acme::Run)] enum Post {}", &[("acme::Run", false)]),
        ("#[acme::run(fast)] union Post {}", &[("acme::run", false)]),
        ("#[run] impl Post {}", &[("run", false)]),
        (
            "#[cfg_attr(unix, derive(Run), run)] struct Post;",
            &[("Run", false), ("run", false)],
        ),
        (
            "/// Text.\n#[must_use] #[doc = \"a\"] #[cfg(unix)] #[repr(C)] #[clippy::msrv = \"1\"] struct Post;",
            &[],
        ),
    ];
    let mut wrong = Vec::new();
    for (text, expected) in rows {
        let facts = facts_of("src/lib.rs", text.as_bytes());
        let own = facts.declarations.iter().find(|one| one.name == "Post");
        let told: Vec<_> = own
            .unwrap_or_else(|| panic!("nothing is declared in {text}"))
            .attributes
            .iter()
            .map(|one| (one.name.as_str(), one.only_fulfils))
            .collect();
        if told != expected {
            wrong.push(format!("{told:?}, not {expected:?}: {text}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn an_implementation_names_its_type_and_its_contract_and_a_trait_those_it_extends() {
    let text = "mod a; use a::{Port as Way, Client}; trait Wide: Way + Send {} impl Way for &Client {} \
                impl<T> Way for T {} impl Way for [u8] {} impl !Send for Client {}";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let told: Vec<_> = facts
        .declarations
        .iter()
        .filter(|one| one.kind == DeclarationKind::Implementation)
        .map(|one| {
            let path = |path: &Option<_>| path.as_ref().map(leads).unwrap_or_default();
            (one.name.as_str(), path(&one.target), path(&one.contract))
        })
        .collect();
    let port = || "import src/a#Port".to_owned();
    assert_eq!(
        told,
        [
            ("Client", "import src/a#Client".to_owned(), port()),
            ("T", "nowhere (T)".to_owned(), port()),
            ("[_]", "nowhere ([_])".to_owned(), port()),
        ]
    );
    let wide: Vec<_> = declared(&facts, "Wide")
        .supertypes
        .iter()
        .map(|one| (one.role, leads(&one.path)))
        .collect();
    assert_eq!(
        wide,
        [
            (SupertypeRole::Extends, port()),
            (
                SupertypeRole::Extends,
                "ambient std:prelude/v1#Send".to_owned()
            ),
        ]
    );
}

#[test]
fn an_import_says_what_it_brings_and_who_may_take_it_on() {
    let text = "mod a; pub use a::send as deliver; use a::{self, b::*}; use post; use post::Kind as _; \
                pub(crate) use crate::x::Y; fn f() { use a::late; } \
                mod inner { use super::a::all::*; }";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let told: Vec<_> = facts
        .imports
        .iter()
        .map(|one| {
            let name = one.name.as_deref().unwrap_or("-");
            (name, leads(&one.path), one.everything, one.exported)
        })
        .collect();
    let expected = [
        ("deliver", "import src/a#send", false, true),
        ("a", "import src#a", false, false),
        ("-", "import src/a/b#*", true, false),
        // The package comes first, and `a::b` may have a module of the name as well.
        (
            "post",
            "import abs:#post or 1:glob src/a/b#post",
            false,
            false,
        ),
        (
            "-",
            "import abs:post#Kind or 1:glob src/a/b/post#Kind",
            false,
            false,
        ),
        ("Y", "import root:x#Y", false, true),
        // What a function or a module inside the file takes in is told by where the import stands.
        ("late", "import src/a#late", false, false),
        ("-", "import src/a/all#*", true, false),
    ]
    .map(|(name, path, everything, exported)| (name, path.to_owned(), everything, exported));
    assert_eq!(told, expected);
}

/// Declarations that the tables of types and values speak of.
const WORLD: &str = "\
use std::future::Future;
use std::sync::Arc;
trait Port { fn send(&self); }
struct Store { id: u8 }
struct Pair(Store, u8);
struct Unit;
enum Shape { Dot, Circle(Store), Rect { side: Store } }
const FIRST: Store = Store { id: 1 };
fn make() -> Store { FIRST }
fn all() -> Vec<Store> { all() }
async fn wait() -> Store { FIRST }
";

#[test]
fn a_type_is_read_as_what_its_members_are_looked_for_in() {
    for (written, expected) in [
        ("Store", "src#Store"),
        ("&'a mut Store", "src#Store"),
        ("&dyn Port", "src#Port"),
        ("&(dyn Port + Send + 'static)", "src#Port"),
        ("Box<Store>", "src#Store~"),
        ("Arc<dyn Port>", "src#Port~"),
        ("Option<&Store>", "std:prelude/v1#Option<src#Store>"),
        ("Result<Store, u8>", "std:prelude/v1#Result<src#Store, u8>"),
        ("impl Port", "(impl Port: src#Port)"),
        (
            "impl Port + Clone",
            "(impl Port + Clone: src#Port + std:prelude/v1#Clone)",
        ),
        ("T", "(T: src#Port + std:prelude/v1#Clone)"),
        ("T::Item", "class (T: src#Port + std:prelude/v1#Clone).Item"),
        ("[Store; 2]", "[_]<src#Store>"),
        ("&[Store]", "[_]<src#Store>"),
        ("(Store, u8)", "(_, _)<src#Store, u8>"),
        ("()", "()"),
        ("*const Store", "*_<src#Store>"),
        ("fn(u8) -> Store", "fn -> src#Store"),
        ("impl Fn(u8) -> Store", "fn -> src#Store"),
        (
            "impl Future<Output = Store>",
            "std:future#Future<src#Store>",
        ),
        ("crate::other::Kind", "root:other#Kind"),
        ("Self", "this"),
    ] {
        let text = format!(
            "{WORLD} impl Unit {{ fn f<'a, T: Port>(self, given: {written}) where T: Clone {{}} }}"
        );
        assert_eq!(local(&text, "given"), expected, "{written}");
        let facts = facts_of("src/lib.rs", text.as_bytes());
        let parameters = &declared(&facts, "Unit::f").parameters;
        assert_eq!(parameters.len(), 2);
        assert_eq!(term(&parameters[1].term), expected, "{written}");
    }
}

#[test]
fn a_declaration_says_what_using_it_gives() {
    let text = "\
struct Bag { items: Vec<u8> }
enum Shape { Dot }
trait Port { type Item; fn send(&self) -> Self::Item; }
impl Bag { fn new() -> Self { } fn quiet(&self) {} async fn later() -> Bag { } }
type Alias = Option<Bag>;
const MOST: u8 = 1;
";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    for (name, expected) in [
        ("Bag::items", "std:prelude/v1#Vec<u8>"),
        ("Shape::Dot", "src#Shape"),
        ("Port::send", "class this.Item"),
        ("Bag::new", "this"),
        ("Bag::quiet", "()"),
        ("Bag::later", "std:future#Future<src#Bag>"),
        ("Alias", "std:prelude/v1#Option<src#Bag>"),
        ("MOST", "u8"),
    ] {
        assert_eq!(term(&declared(&facts, name).result), expected, "{name}");
    }
}

#[test]
fn a_value_has_the_type_that_its_expression_gives() {
    for (written, expected) in [
        ("make()", "src#make()"),
        ("Store::open()", "class src#Store.open()"),
        // The types that a use writes itself, without the lifetimes.
        ("make::<'static, Unit>()", "src#make<src#Unit>()"),
        ("make::<Unit>", "fn -> src#make<src#Unit>()"),
        ("Pair::<Unit>(store, 1)", "src#Pair<src#Unit>"),
        ("Pair::<Unit>", "fn -> src#Pair<src#Unit>"),
        ("Store::open::<Unit>()", "class src#Store.open<src#Unit>()"),
        ("Dot::<Unit>()", "class src#Shape.Dot<src#Unit>()"),
        (
            "store.open::<Unit>().close()",
            "src#Store.open<src#Unit>().close()",
        ),
        ("store.open().close()", "src#Store.open().close()"),
        ("store.id", "src#Store.id"),
        ("&mut (store)", "src#Store"),
        ("*store", "src#Store~"),
        ("Store { id: 1 }", "src#Store"),
        ("Pair(store, 1)", "src#Pair"),
        ("Unit", "src#Unit"),
        ("FIRST", "src#Store"),
        ("make", "fn -> src#make()"),
        ("Shape::Dot", "class src#Shape.Dot"),
        ("Shape::Circle(store)", "class src#Shape.Circle()"),
        ("Some(store)", "std:prelude/v1#Option<src#Store>"),
        // What the standard library is known to do.
        ("store.open()?", "each src#Store.open()~"),
        ("wait().await", "await src#wait()~"),
        ("maybe?", "src#Store~"),
        ("maybe.unwrap()", "src#Store~"),
        ("maybe.as_ref().expect(\"a\")", "src#Store~"),
        ("maybe.clone()", "std:prelude/v1#Option<src#Store>~"),
        ("stores.iter()", "std:prelude/v1#Vec<src#Store>~"),
        ("all().iter()", "src#all()~"),
        ("Box::new(store)", "src#Store~"),
        ("Arc::new(store)", "src#Store~"),
        ("stores[0]", "src#Store~"),
        ("stores[1..]", "std:prelude/v1#Vec<src#Store>~"),
        // An index may be the key of a map as well.
        ("all()[key]", "?UnknownReceiver"),
        // Every way of a condition has one type, and one that ends has none.
        ("if key { store } else { return }", "src#Store"),
        ("if key { panic!() } else { make() }", "src#make()"),
        ("match key { 0 => return, _ => make() }", "src#make()"),
        ("{ let x = 1; store }", "src#Store"),
        ("unsafe { store }", "src#Store"),
        ("loop { break store; }", "src#Store"),
        ("(store, key < 1)", "(_, _)<src#Store, bool>"),
        ("(store, 1).0", "src#Store"),
        ("[store]", "[_]<src#Store>"),
        ("\"a\"", "str"),
        ("1 as u8", "u8"),
        ("|x: u8| store", "fn -> src#Store^"),
        ("async { store }", "std:future#Future<src#Store>"),
        ("format!(\"a\")", "std:prelude/v1#String"),
        ("other!()", "?MacroCall"),
        ("-key", "?UnknownReceiver"),
    ] {
        let text = format!(
            "{WORLD} use Shape::Dot; \
             fn f(store: Store, stores: Vec<Store>, maybe: Option<Store>, key: u8) \
             {{ let value = {written}; }}"
        );
        assert_eq!(local(&text, "value"), expected, "{written}");
    }
}

#[test]
fn a_name_of_another_module_stands_for_whatever_is_declared_there() {
    for (written, expected) in [
        ("MAIN", "value src/shop#MAIN"),
        ("shop::MAIN", "value src/shop#MAIN"),
        // What is a member of a type is found through that.
        ("Small", "class src/shop#Size.Small"),
        ("Shop::FIRST", "class src/shop#Shop.FIRST"),
    ] {
        let text = format!(
            "mod shop; use shop::{{MAIN, Shop, Size::Small}}; fn f() {{ let got = {written}; }}"
        );
        assert_eq!(local(&text, "got"), expected, "{written}");
    }
}

#[test]
fn a_pattern_gives_each_variable_its_part_and_every_read_says_it_again() {
    for (body, mark, expected) in [
        ("if let Some(a) = maybe { a; }", "a@2", "src#Store~"),
        (
            "let Some(a) = make().find() else { return }; a;",
            "a@2",
            "each src#make().find()~",
        ),
        (
            "while let Ok(ref mut a) = make().find() { a; }",
            "a@2",
            "each src#make().find()~",
        ),
        (
            "match maybe { Some(a) if a.id > 1 => a, _ => store };",
            "a@2",
            "src#Store~",
        ),
        ("let (a, b) = (store, 1); b;", "a", "src#Store"),
        ("let (a, b) = (store, 1); b;", "b@2", "{integer}"),
        ("let Pair(a, _) = pair;", "a", "src#Pair.0"),
        ("let Store { id } = store; id;", "id", "src#Store.id"),
        ("let Store { id: a } = store; a;", "a@2", "src#Store.id"),
        (
            "if let Shape::Circle(a) = shape {}",
            "a",
            "class src#Shape.Circle.0",
        ),
        (
            "if let Shape::Rect { side: a } = shape {}",
            "a",
            "class src#Shape.Rect.side",
        ),
        ("for a in stores { a; }", "a@2", "src#Store~"),
        ("for &a in all().iter() {}", "a", "each src#all()~~"),
        (
            "let a @ Some(b) = maybe;",
            "a",
            "std:prelude/v1#Option<src#Store>",
        ),
        ("let a @ Some(b) = maybe;", "b", "src#Store~"),
        ("let [a, ..] = stores;", "a", "src#Store~"),
        ("let a: Store = strange(); a;", "a@2", "src#Store"),
        ("let g = |a, b: Store| a;", "a@2", "?UnknownReceiver"),
        ("let g = |a, b: Store| b;", "b@2", "src#Store"),
        ("let g = |_: u8| make(); let a = g(1);", "a", "src#make()"),
        // A variable that gets its value later, and one that is hidden for a while.
        (
            "let a; if key { a = make(); } else { return; } a;",
            "a@3",
            "src#make()",
        ),
        ("let a = store; { let a = pair; a; } a;", "a@3", "src#Pair"),
        ("let a = store; { let a = pair; a; } a;", "a@4", "src#Store"),
        ("let a = store; let a = a.id; a;", "a@3", "src#Store"),
        ("println!(\"{store} {0}\", 1);", "store", "src#Store"),
        // Many packages have a result of their own that holds what the one of the library does.
        (
            "let a: crate::other::Result<Store> = b(); let c = a?;",
            "c",
            "src#Store~",
        ),
        // A block that is left by its name goes on behind it, with what was given on the way.
        (
            "let a = 'b: { if key { break 'b store; } return }; a;",
            "a@2",
            "src#Store",
        ),
        ("let a; 'b: { a = store; break 'b; } a;", "a@3", "src#Store"),
    ] {
        let start = format!(
            "{WORLD} fn f(store: Store, stores: Vec<Store>, maybe: Option<Store>, pair: Pair, \
             shape: Shape, key: bool) {{ "
        );
        // The names are looked for in the body alone.
        let text = format!("{start}{body} }}");
        let facts = facts_of("src/lib.rs", text.as_bytes());
        let at = u32::try_from(start.len()).unwrap() + offset(body, mark);
        let found = facts.locals.iter().find(|one| one.site.span.start == at);
        let told = found.map(|one| term(&one.term));
        assert_eq!(told.as_deref(), Some(expected), "{mark} in {body}");
    }
}

#[test]
fn self_has_the_type_whose_member_runs() {
    let text = "struct A; impl A { fn f(&self) { self; } fn g(self: Box<Self>) { self; } }";
    assert_eq!(local(text, "self"), "this");
    assert_eq!(local(text, "self@2"), "this");
    assert_eq!(local(text, "self@4"), "this~");
}

#[test]
fn a_condition_stands_on_everything_below_it() {
    let text = "\
#[cfg(unix)] mod x;
#[cfg( feature = \"a b\" )] pub use x::go;
#[cfg(unix)] mod inner { #[cfg(windows)] fn both() { go(); } }
#[cfg_attr(unix, cfg(windows))] fn implied() {}
#[cfg_attr(unix, derive(Clone))] struct Always;
struct Bag { #[cfg(unix)] size: u8 }
enum Shape { #[cfg(unix)] Dot }
fn f() { #[cfg(unix)] send(); send(); match 1 { #[cfg(unix)] 1 => send(), _ => {} } }
";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    assert_eq!(conditions(&facts.children[0].conditions), ["unix"]);
    assert_eq!(
        conditions(&facts.imports[0].conditions),
        ["feature=\"a b\""]
    );
    for (name, expected) in [
        ("inner", &["unix"][..]),
        ("inner::both", &["unix", "windows"]),
        ("implied", &["any(not(unix),windows)"]),
        ("Always", &[]),
        ("Bag::size", &["unix"]),
        ("Bag", &[]),
        ("Shape::Dot", &["unix"]),
    ] {
        assert_eq!(
            conditions(&declared(&facts, name).conditions),
            expected,
            "{name}"
        );
    }
    for (mark, expected) in [
        ("go", &["feature=\"a b\""][..]),
        ("go@2", &["unix", "windows"]),
        ("send", &["unix"]),
        ("send@2", &[]),
        ("send@3", &["unix"]),
    ] {
        let found = references_at(&facts, text, mark);
        assert_eq!(conditions(&found[0].conditions), expected, "{mark}");
    }

    let whole = "#![cfg(unix)] mod x; fn f() {}";
    let facts = facts_of("src/lib.rs", whole.as_bytes());
    assert_eq!(conditions(&declared(&facts, "f").conditions), ["unix"]);
    assert_eq!(conditions(&facts.children[0].conditions), ["unix"]);
}

#[test]
fn two_long_conditions_that_begin_alike_are_not_one() {
    let long = |last: &str| format!("any({}{last})", "feature = \"wide\", ".repeat(100));
    let text = format!(
        "#[cfg({})] fn a() {{}} #[cfg({})] fn b() {{}}",
        long("unix"),
        long("windows")
    );
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let told = |name| declared(&facts, name).conditions.clone();
    assert_eq!(told("a").len(), 1);
    assert_ne!(told("a"), told("b"));
}

#[test]
fn what_is_there_for_tests_only_says_so() {
    for (file, text, test) in [
        ("src/lib.rs", "fn f() {}", false),
        ("src/lib.rs", "#[test] fn f() {}", true),
        (
            "src/lib.rs",
            "#[tokio::test(flavor = \"x\")] async fn f() {}",
            true,
        ),
        ("src/lib.rs", "#[cfg(test)] fn f() {}", true),
        ("src/lib.rs", "#[cfg(all(test, unix))] fn f() {}", true),
        ("src/lib.rs", "#[cfg(any(test, unix))] fn f() {}", false),
        ("src/lib.rs", "#[cfg(not(test))] fn f() {}", false),
        ("src/lib.rs", "#[cfg(/* only */ test)] fn f() {}", true),
        ("src/lib.rs", "#[cfg_attr(unix, test)] fn f() {}", true),
        ("tests/smoke.rs", "fn f() {}", true),
        ("src/widget_tests.rs", "fn f() {}", true),
        ("src/tests.rs", "fn f() {}", true),
        ("src/latest.rs", "fn f() {}", false),
    ] {
        let facts = facts_of(file, text.as_bytes());
        assert_eq!(declared(&facts, "f").test, test, "{file}: {text}");
    }
    let facts = facts_of(
        "src/lib.rs",
        b"#[cfg(test)] mod tests { struct A; impl A { fn f() {} } }",
    );
    assert!(facts.declarations.iter().all(|one| one.test));
}

#[test]
fn a_macro_hides_what_is_called_in_it_unless_it_only_prints_or_compares() {
    let text = "\
fn f(a: u8) {
    twice!(send(a));
    other!(kept, \"told\", \"two words\");
    assert_eq!(read(), 1);
    println!(\"{}\", format!(\"{a} {LAST:?} \\u{fe}\", read()));
    write!(out, \"{}\", twice!(send()));
    assert!(1 => read());
}";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    assert_eq!(
        gaps(&facts, text),
        ["MacroCall twice", "MacroCall twice", "MacroCall assert"]
    );
    let calls = |name: &str| {
        let called = |one: &&yw_code_model::facts::Reference| {
            one.name == name && one.role == ReferenceRole::Call
        };
        facts.references.iter().filter(called).count()
    };
    assert_eq!((calls("read"), calls("send")), (2, 0));
    let words: BTreeSet<&str> = facts.words.iter().map(String::as_str).collect();
    assert!(words.is_superset(&BTreeSet::from(["send", "a", "kept", "told", "read"])));
    assert!(!words.contains("two") && !words.contains("f"));
    assert_eq!(references_at(&facts, text, "LAST").len(), 1);
    // The number of a letter is no name.
    assert_eq!(references_at(&facts, text, "fe").len(), 0);
    assert_eq!(
        references_at(&facts, text, "twice")[0].role,
        ReferenceRole::Macro
    );
}

#[test]
fn a_macro_of_the_file_is_asked_before_the_one_of_the_library() {
    let text = "macro_rules! println { ($e:expr) => { send($e) } } fn f() { println!(go()); }";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    assert_eq!(gaps(&facts, text), ["MacroCall println"]);
    assert!(facts.words.contains(&"send".to_owned()));
}

#[test]
fn names_in_attributes_can_be_found_as_words() {
    let text =
        "#[serde(with = \"stamp\", rename = \"a-b\")] struct A { #[made(by = maker)] a: u8 }";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let words: BTreeSet<&str> = facts.words.iter().map(String::as_str).collect();
    assert!(words.is_superset(&BTreeSet::from(["stamp", "maker"])));
    assert!(!words.contains("a-b"));
}

#[test]
fn a_module_that_is_moved_by_an_attribute_is_not_looked_for_where_its_name_says() {
    let text = "#[path = \"far.rs\"] mod near; fn f() { near::go(); }";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    assert_eq!(facts.children, []);
    assert_eq!(gaps(&facts, text), ["UnresolvedName near"]);
    assert_eq!(
        facts.gaps[0].detail.as_deref(),
        Some("#[path = \"far.rs\"]")
    );
    assert_eq!(leads_from("src/lib.rs", text, "go"), "nowhere (near::go)");
}

#[test]
fn what_is_broken_leaves_a_gap_and_the_rest_its_facts() {
    let text = "fn a() { let x = ; b(); } impl A { fn c() {} fn d( } fn e() {}";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    assert_eq!(gaps(&facts, text), ["GrammarError =", "GrammarError fn d("]);
    let names: Vec<_> = facts
        .declarations
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["a", "A", "c", "e"]);
    assert_eq!(references_at(&facts, text, "b").len(), 1);
    assert!(facts.words.contains(&"d".to_owned()));
}

#[test]
fn a_text_that_is_broken_as_a_whole_still_tells_the_items_in_it() {
    let text = "#[cfg(unix)] fn whole() { go(); } #[cfg(test)] fn a() {{{ struct Late;";
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let (gap, _) = facts.gaps.split_first().expect("a gap");
    assert_eq!(
        (gap.reason, gap.site.map(|site| site.span.start)),
        (GapReason::GrammarError, Some(0))
    );
    let told: Vec<_> = facts
        .declarations
        .iter()
        .map(|one| (one.name.as_str(), &one.conditions[..], one.test))
        .collect();
    // What was said of the function that breaks off is not said of the type behind it.
    let unix = [Condition::of("unix")];
    assert_eq!(told, [("whole", &unix[..], false), ("Late", &[], false)]);
    assert_eq!(references_at(&facts, text, "go").len(), 1);
}

/// A budget that is over before anything was read.
struct Over;

impl Budget for Over {
    fn stop(&self) -> Option<StopReason> {
        Some(StopReason::Time)
    }
}

#[test]
fn a_file_that_cannot_be_read_whole_states_nothing_but_that() {
    let large = "fn a() {}\n".repeat(300_000);
    let slow = "fn a() { b(); }\n".repeat(5000);
    for (what, facts, reason) in [
        (
            "no UTF-8",
            facts_of("a.rs", b"fn a() {}\n\xff\n"),
            GapReason::GrammarError,
        ),
        (
            "binary",
            facts_of("a.rs", b"fn a() {}\0"),
            GapReason::GrammarError,
        ),
        (
            "large",
            facts_of("a.rs", large.as_bytes()),
            GapReason::FileTooLarge,
        ),
        (
            "slow",
            facts_within("a.rs", slow.as_bytes(), &Over),
            GapReason::GrammarError,
        ),
    ] {
        assert_eq!(facts.gaps.len(), 1, "{what}");
        assert_eq!(
            (facts.gaps[0].reason, facts.gaps[0].site),
            (reason, None),
            "{what}"
        );
        assert!(facts.gaps[0].detail.is_some(), "{what}");
        assert!(
            facts.declarations.is_empty() && facts.references.is_empty(),
            "{what}"
        );
        assert!(facts.lines.length() > 0, "{what}");
    }
}

#[test]
fn a_file_with_too_many_facts_keeps_the_first_and_says_where_it_ended() {
    let text = "fn a() { b(); }\n".repeat(40_000);
    let facts = facts_of("src/lib.rs", text.as_bytes());
    let kept = facts.declarations.len() + facts.references.len();
    assert_eq!(kept, MOST_FACTS);
    assert_eq!(facts.gaps.len(), 1);
    assert_eq!(facts.gaps[0].reason, GapReason::TooManyFacts);
    let last = facts.references.last().unwrap().site.span.end;
    assert!(facts.gaps[0].site.unwrap().span.start >= last);
}

#[test]
fn no_text_is_nested_too_deep_or_chained_too_long() {
    let depth = 20_000;
    let chain = format!(
        "struct Bag; impl Bag {{ fn finish(self) {{}} }} fn f(bag: Bag) {{ bag{}.finish(); }}",
        ".with()".repeat(depth)
    );
    let facts = facts_of("src/lib.rs", chain.as_bytes());
    let calls = |name: &str| {
        let named = facts.references.iter().filter(|one| one.name == name);
        named.map(|one| target(&one.target)).collect::<Vec<_>>()
    };
    assert_eq!(calls("with").len(), depth);
    assert_eq!(calls("with")[1], "src#Bag.with() . with");
    assert_eq!(calls("finish"), ["?TermTooLarge . finish"]);

    for (start, open, inner, close, end) in [
        ("fn f() ", "{ ", "go();", "}", ""),
        ("fn f() { g", "(g", "()", ")", "; }"),
        ("fn f() { let x = ", "Some(", "go()", ")", "; }"),
        ("fn f() ", "{ if a { fn g() { ", "go();", "} } }", ""),
        ("", "mod m { ", "fn f() { go(); }", "}", ""),
        ("fn f() { let x = ", "|a| ", "a", "", "; }"),
        ("fn f() { let x = ", "format!(", "go()", ")", "; }"),
        ("type A = ", "Vec<", "Bag", ">", ";"),
        ("fn f() { let ", "Some(", "a", ")", " = b; a; }"),
        ("use ", "a::{", "b", "}", ";"),
        ("fn f() { ", "a::", "b", "", "(); }"),
        ("fn f() { let x; ", "if a { ", "x = b();", "}", " x; }"),
    ] {
        let text = format!(
            "{start}{}{inner}{}{end}",
            open.repeat(depth),
            close.repeat(depth)
        );
        facts_of("src/lib.rs", text.as_bytes());
    }
}

#[test]
fn a_digest_tells_what_users_of_a_declaration_depend_on() {
    // What stays the same: the signature, the body.
    for (name, before, after, signature, body) in [
        (
            "a",
            "fn a(x: u8) { b(x) }",
            "fn a(\n    x: u8,\n) {\n    b(x) // so\n}",
            true,
            true,
        ),
        (
            "a",
            "fn a() { match x { 1 => {} 2 => {} } }",
            "fn a() { match x { 1 => {}, 2 => {} } }",
            true,
            true,
        ),
        (
            "a",
            "fn a() -> (u8,) { (1,) }",
            "fn a() -> (u8) { (1) }",
            false,
            false,
        ),
        (
            "a",
            "fn a() -> (u8,) { (1,) }",
            "fn a() -> (u8 /* b */,) { (1 /* c */,) }",
            true,
            true,
        ),
        // What a module takes in for itself is no part of what it says to others, and what it passes on is.
        (
            "a",
            "mod a { fn b() {} }",
            "mod a { use c::D; extern crate e; fn b() {} }",
            true,
            true,
        ),
        (
            "a::b",
            "mod a { fn b() {} }",
            "mod a { #[f] use c::D; fn b() {} }",
            true,
            true,
        ),
        (
            "a",
            "mod a { pub use c::D; }",
            "mod a { pub use c::E; }",
            false,
            true,
        ),
        ("a", "fn a() { m!(b,) }", "fn a() { m!(b) }", true, false),
        (
            "A",
            "struct A { b: u8 }",
            "struct A { b: u16 }",
            false,
            true,
        ),
        ("A", "#[derive(Clone)] struct A;", "struct A;", false, true),
        ("A", "enum A { B }", "enum A { B, C }", false, true),
        ("A", "const A: u8 = 1;", "const A: u8 = 2;", true, false),
        (
            "A",
            "const A: &str = \"b\";",
            "const A: &str = \"c\";",
            true,
            false,
        ),
        (
            "A",
            "trait A { fn b() {} }",
            "trait A { fn b() { c() } }",
            true,
            true,
        ),
        ("A", "trait A {}", "trait A: B {}", false, true),
        (
            "a",
            "macro_rules! a { () => { b } }",
            "macro_rules! a { () => { c } }",
            false,
            true,
        ),
    ] {
        let told = |text: &str| {
            let facts = facts_of("src/lib.rs", text.as_bytes());
            let found = declared(&facts, name);
            (found.signature, found.body)
        };
        let (one, other) = (told(before), told(after));
        assert_eq!(
            one.0 == other.0,
            signature,
            "the signature: {before} / {after}"
        );
        assert_eq!(one.1 == other.1, body, "the body: {before} / {after}");
    }
    let renamed = |text: &str, name: &str| {
        let facts = facts_of("src/lib.rs", text.as_bytes());
        let found = declared(&facts, name).clone();
        (found.signature, found.body, found.tokens)
    };
    assert_eq!(
        renamed("fn a() { c() }", "a"),
        renamed("fn b() { c() }", "b")
    );
}

#[test]
fn one_text_gives_the_same_facts_every_time() {
    let text =
        format!("{WORLD} mod x; mod y; use x::*; use y::*; fn f() {{ go(); twice!(a, b(), c); }}");
    let facts = facts_of("src/lib.rs", text.as_bytes());
    // What a map would hand out in any order: places of a name, and words.
    assert_eq!(
        target(&references_at(&facts, &text, "go")[0].target),
        "glob src/x#go or glob src/y#go"
    );
    assert_eq!(facts.words, ["a", "b", "c"]);
    let first = facts.canonical().unwrap();
    for _ in 0..5 {
        let again = facts_within("src/lib.rs", text.as_bytes(), &Unlimited);
        assert_eq!(again.canonical().unwrap(), first);
    }
}

/// A budget that counts how often it was asked.
struct Asked(Cell<u32>);

impl Budget for Asked {
    fn stop(&self) -> Option<StopReason> {
        self.0.set(self.0.get() + 1);
        None
    }
}

#[test]
fn a_budget_is_asked_again_and_again_while_a_file_is_read() {
    let asked = Asked(Cell::new(0));
    facts_within(
        "src/lib.rs",
        "fn a() { b(); }\n".repeat(20_000).as_bytes(),
        &asked,
    );
    assert!(asked.0.get() > 10, "asked {} times", asked.0.get());
}
