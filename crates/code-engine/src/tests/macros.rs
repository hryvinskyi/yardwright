//! What a macro may declare where nobody sees it.

use yw_code_model::facts::{DeclarationKind, NameGround, ReferenceRole, Target};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Origin, TermKind};

use super::support::{
    Graph, Repository, Told, caller, candidate, declared, imported, member, named, one_of,
    package_module, path, told, tree, with_origin,
};

const ASK: &str = "fn ask() { send() }";

fn expand(file: &mut FactsBuilder, piece: &str) {
    let far = Target::Path(imported(tree("src::macros"), "make"));
    file.refer(ReferenceRole::Macro, piece, "make", far);
}

/// A module `a` with this text, in which `make!()` is a macro and `mod inner` a module, and one `b`
/// that has `send`.
fn world(text: &'static str) -> Repository {
    Repository::default()
        .file("src/a.rs", "src::a", text, |file| {
            for (start, kind, name) in [
                ("mod inner", DeclarationKind::Module, "inner"),
                ("fn other", DeclarationKind::Function, "other"),
                ("fn send", DeclarationKind::Function, "send"),
            ] {
                if let Some(at) = text.find(start) {
                    file.declare(kind, text.split_at(at).1, name);
                }
            }
            if text.contains("make!()") {
                expand(file, "make!()");
            }
        })
        .file("src/b.rs", "src::b", "fn send() {}", |file| {
            file.declare(DeclarationKind::Function, "fn send() {}", "send");
        })
}

fn asked(text: &'static str, ranks: &[(&str, NameGround, u8)]) -> Graph {
    let path = ranks
        .iter()
        .map(|(module, ground, rank)| candidate(tree(module), "send", *ground, *rank))
        .collect();
    world(text)
        .file("src/ask.rs", "src::ask", ASK, |file| {
            caller(file, ASK, "ask", "send", Target::Path(one_of(path)));
        })
        .graph()
}

fn told_of(graph: &Graph) -> Told {
    graph.told("src/ask.rs", ASK, "send")
}

#[test]
fn a_macro_outside_every_function_may_declare_a_name_that_nothing_else_has() {
    let unresolved = || told(&[], &[GapReason::UnresolvedName]);
    let hidden = || told(&[], &[GapReason::MacroCall]);
    for (text, module, expected) in [
        ("make!()", "src::a", hidden()),
        ("fn other() { make!() }", "src::a", unresolved()),
        ("mod inner { make!() }", "src::a", unresolved()),
        ("mod inner { make!() }", "src::a::inner", hidden()),
        (
            "make!(); fn send() {}",
            "src::a",
            told(&["proven src/a.rs#send()"], &[]),
        ),
    ] {
        let graph = asked(text, &[(module, NameGround::Import, 0)]);
        assert_eq!(told_of(&graph), expected, "{text} {module}");
    }
}

#[test]
fn the_gap_names_the_place_of_the_macro_and_the_name_that_was_looked_for() {
    let graph = asked("fn x() {} make!()", &[("src::a", NameGround::Import, 0)]);
    let resolution = graph.resolution("src/ask.rs", ASK, "send");
    let [gap] = resolution.gaps.as_slice() else {
        panic!("one gap and not {:?}", resolution.gaps);
    };
    assert_eq!(gap.path, Some(path("src/a.rs")));
    let at = graph.offset("src/a.rs", "make!()", "make");
    assert_eq!(gap.site.unwrap().span.start, at);
    assert_eq!(gap.detail.as_deref(), Some("send"));
}

#[test]
fn a_glob_over_a_file_with_a_macro_proves_nothing_of_what_it_does_not_have() {
    use NameGround::{Glob, SameModule};
    let b = "src/b.rs#send()";
    for ranks in [
        [("src::a", Glob, 0), ("src::b", Glob, 0)],
        [("src::a", Glob, 0), ("src::b", SameModule, 1)],
    ] {
        let told_with = |text| told_of(&asked(text, &ranks));
        assert_eq!(
            told_with("fn other() { make!() }"),
            told(&[&format!("proven {b}")], &[])
        );
        assert_eq!(
            told_with("make!()"),
            told(&[&format!("possible {b}")], &[GapReason::MacroCall])
        );
    }
}

#[test]
fn a_macro_in_the_file_itself_may_declare_what_a_glob_brings_in() {
    let told_with = |own: &str| {
        let text = format!("{own} {ASK}");
        world("fn send() {}")
            .file("src/ask.rs", "src::ask", &text, |file| {
                if own == "make!();" {
                    expand(file, "make!()");
                }
                let glob = candidate(tree("src::a"), "send", NameGround::Glob, 0);
                caller(file, ASK, "ask", "send", Target::Path(one_of(vec![glob])));
            })
            .graph()
            .told("src/ask.rs", ASK, "send")
    };
    assert_eq!(told_with(""), told(&["proven src/a.rs#send()"], &[]));
    assert_eq!(
        told_with("make!();"),
        told(&["possible src/a.rs#send()"], &[GapReason::MacroCall])
    );
}

#[test]
fn what_a_module_takes_in_with_a_glob_stands_behind_what_its_macros_may_declare() {
    let told_with = |text: &'static str| {
        Repository::default()
            .file("src/b.rs", "src::b", "fn send() {}", |file| {
                file.declare(DeclarationKind::Function, "fn send() {}", "send");
            })
            .file("src/a.rs", "src::a", text, |file| {
                let all = file.import("use b;", None, imported(tree("src::b"), "*"));
                all.everything = true;
                all.exported = true;
                if text.contains("make!()") {
                    expand(file, "make!()");
                }
            })
            .file("src/ask.rs", "src::ask", ASK, |file| {
                let send = Target::Path(imported(tree("src::a"), "send"));
                caller(file, ASK, "ask", "send", send);
            })
            .graph()
            .told("src/ask.rs", ASK, "send")
    };
    assert_eq!(told_with("use b;"), told(&["proven src/b.rs#send()"], &[]));
    assert_eq!(
        told_with("use b; make!()"),
        told(&["possible src/b.rs#send()"], &[GapReason::MacroCall])
    );
}

#[test]
fn a_macro_in_a_type_or_in_a_block_may_give_the_type_a_member_and_no_other_one() {
    let text = "\
struct Item;
trait Go { fn go() { 1 } }
impl Item { make!(); fn own() { 2 } }
impl Go for Item {}
trait Wide { many!(); }
fn ask() { it.go(); it.own(); it.gone(); wide.gone(); }";
    let local = |name| imported(tree("src::a"), name);
    let graph = Repository::default()
        .file("src/a.rs", "src::a", text, |file| {
            use DeclarationKind::{Implementation, Method, Trait, Type};
            file.declare(Type, "struct Item;", "Item");
            file.declare(Trait, "trait Go { fn go() { 1 } }", "Go");
            file.declare(Method, "fn go() { 1 }", "go");
            let own = "impl Item { make!(); fn own() { 2 } }";
            file.declare(Implementation, own, "Item").target = Some(local("Item"));
            file.declare(Method, "fn own() { 2 }", "own");
            expand(file, "make!()");
            let block = file.declare(Implementation, "impl Go for Item {}", "Item");
            block.target = Some(local("Item"));
            block.contract = Some(local("Go"));
            file.declare(Trait, "trait Wide { many!(); }", "Wide");
            let far = Target::Path(imported(tree("src::macros"), "many"));
            file.refer(ReferenceRole::Macro, "many!()", "many", far);
            let ask = "fn ask() { it.go(); it.own(); it.gone(); wide.gone(); }";
            file.declare(DeclarationKind::Function, ask, "ask");
            for name in ["go", "own", "gone"] {
                let target = member(named(local("Item")), name);
                file.refer(ReferenceRole::Call, &format!("it.{name}"), name, target);
            }
            let target = member(named(local("Wide")), "gone");
            file.refer(ReferenceRole::Call, "wide.gone", "gone", target);
        })
        .graph();
    let hidden = [GapReason::MacroCall];
    for (piece, name, expected) in [
        ("it.own", "own", told(&["proven src/a.rs#Item::own()"], &[])),
        (
            "it.go",
            "go",
            told(&["possible src/a.rs#Go::go()"], &hidden),
        ),
        ("it.gone", "gone", told(&[], &hidden)),
        ("wide.gone", "gone", told(&[], &hidden)),
    ] {
        assert_eq!(graph.told("src/a.rs", piece, name), expected, "{piece}");
    }
}

#[test]
fn a_called_macro_is_never_a_function_of_its_name() {
    let text = "fn write() {} macro many {}";
    let from_support = |name| candidate(tree("src::support"), name, NameGround::Import, 0);
    let told_of = [
        ("write", vec![from_support("write")]),
        ("many", vec![from_support("many")]),
    ]
    .map(|(name, candidates)| {
        let ask = format!("{name}!()");
        Repository::default()
            .file("src/support.rs", "src::support", text, |file| {
                let nothing = declared(TermKind::Builtin("()".to_owned()));
                file.declare(DeclarationKind::Function, "fn write() {}", "write")
                    .result = nothing;
                let hidden = TermKind::Unknown(GapReason::MacroCall);
                file.declare(DeclarationKind::Function, "macro many {}", "many")
                    .result = with_origin(Origin::Inferred, hidden);
            })
            .file("src/ask.rs", "src::ask", &ask, |file| {
                let target = Target::Path(one_of(candidates));
                file.refer(ReferenceRole::Macro, &ask, name, target);
            })
            .graph()
            .told("src/ask.rs", &ask, name)
    });
    assert_eq!(
        told_of,
        [
            told(&[], &[GapReason::UnresolvedName]),
            told(&["proven src/support.rs#many()"], &[]),
        ]
    );
}

#[test]
fn a_macro_of_the_language_is_meant_only_where_the_import_of_its_name_brings_something_else() {
    let text = "fn write() {} use far::check;";
    let told_of = ["write", "inner", "check", "gone"].map(|name| {
        let ask = format!("{name}!()");
        let graph = Repository::default()
            .file("src/support.rs", "src::support", text, |file| {
                file.declare(DeclarationKind::Function, "fn write() {}", "write")
                    .result = declared(TermKind::Builtin("()".to_owned()));
                let far = imported(package_module("far", ""), "check");
                file.import("use far::check;", Some("check"), far).exported = true;
            })
            .file("src/support/inner.rs", "src::support::inner", "", |_| {})
            .file("src/ask.rs", "src::ask", &ask, |file| {
                let target = Target::Path(one_of(vec![
                    candidate(tree("src::support"), name, NameGround::Import, 0),
                    candidate(package_module("std", ""), name, NameGround::Ambient, 1),
                ]));
                file.refer(ReferenceRole::Macro, &ask, name, target);
            })
            .graph();
        let resolution = graph.resolution("src/ask.rs", &ask, name);
        assert_eq!(resolution.targets, [], "{name}");
        let gaps = resolution.gaps.into_iter();
        let gaps: Vec<_> = gaps
            .map(|gap| (gap.reason, gap.detail.unwrap_or_default()))
            .collect();
        (name, gaps)
    });
    let outside = |package: &str| vec![(GapReason::ExternalPackage, package.to_owned())];
    assert_eq!(
        told_of,
        [
            ("write", outside("std")),
            ("inner", outside("std")),
            ("check", outside("far")),
            ("gone", vec![(GapReason::UnresolvedName, "gone".to_owned())]),
        ]
    );
}
