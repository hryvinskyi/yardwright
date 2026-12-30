//! What a module keeps to itself, and who comes to it all the same.

use yw_code_model::facts::{DeclarationKind, NameGround, ReferenceRole, Target, Visibility};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;

use super::support::{Repository, Told, caller, imported, path, told, tree};

const SEND: &str = "fn send() {}";
const ASK: &str = "fn ask() { send() }";

fn keep(file: &mut FactsBuilder) {
    file.declare(DeclarationKind::Function, SEND, "send")
        .visibility = Visibility::Private;
}

fn nothing(reason: GapReason) -> Told {
    told(&[], &[reason])
}

/// What is told of a call of `send` that names the module `a::b`.
fn asked(repository: Repository, at: &str, module: &str) -> Told {
    repository
        .file(at, module, ASK, |file| {
            let send = Target::Path(imported(tree("a::b"), "send"));
            caller(file, ASK, "ask", "send", send);
        })
        .graph()
        .told(at, ASK, "send")
}

#[test]
fn what_a_module_keeps_to_itself_is_reached_from_where_its_language_lets_it() {
    use GapReason::UnresolvedName;
    let proven = |label: &str| told(&[&format!("proven {label}")], &[]);
    for (at, ask, module, expected) in [
        ("a/b.js", "ask.js", "ask", nothing(UnresolvedName)),
        ("a/b.ts", "a/b/ask.ts", "a::b::ask", nothing(UnresolvedName)),
        ("a/b.py", "ask.py", "ask", proven("a/b.py#send()")),
        ("a/b.rs", "ask.rs", "ask", nothing(UnresolvedName)),
        ("a/b.rs", "a.rs", "a", nothing(UnresolvedName)),
        ("a/b.rs", "a/b/ask.rs", "a::b::ask", proven("a/b.rs#send()")),
    ] {
        let kept = Repository::default().file(at, "a::b", SEND, keep);
        assert_eq!(asked(kept, ask, module), expected, "{at} {ask}");
    }
}

#[test]
fn what_a_file_takes_in_for_itself_is_kept_like_its_own() {
    let unresolved = || nothing(GapReason::UnresolvedName);
    for (extension, in_function, expected) in [
        ("js", false, unresolved()),
        ("py", false, told(&["proven far.py#send()"], &[])),
        ("py", true, unresolved()),
    ] {
        let taking = Repository::default()
            .file(&format!("far.{extension}"), "far", SEND, |file| {
                file.declare(DeclarationKind::Function, SEND, "send");
            })
            .file(
                &format!("a/b.{extension}"),
                "a::b",
                "fn run() { use send }",
                |file| {
                    if in_function {
                        let run = "fn run() { use send }";
                        file.declare(DeclarationKind::Function, run, "run");
                    }
                    file.import("use send", Some("send"), imported(tree("far"), "send"));
                },
            );
        let ask = format!("ask.{extension}");
        assert_eq!(
            asked(taking, &ask, "ask"),
            expected,
            "{extension} {in_function}"
        );
    }
}

#[test]
fn a_private_macro_of_rust_is_seen_by_what_stands_behind_it() {
    let text = "macro many {}";
    let graph = Repository::default()
        .file("a/b.rs", "a::b", text, |file| {
            file.declare(DeclarationKind::Other, text, "many")
                .visibility = Visibility::Private;
        })
        .file("ask.rs", "ask", "many!()", |file| {
            let many = Target::Path(imported(tree("a::b"), "many"));
            file.refer(ReferenceRole::Macro, "many!()", "many", many);
        })
        .graph();
    assert_eq!(
        graph.told("ask.rs", "many!()", "many"),
        told(&["proven a/b.rs#many"], &[])
    );
}

#[test]
fn a_name_that_a_file_computes_outside_every_function_may_be_offered_too() {
    use GapReason::{DynamicName, UnresolvedName};
    let text = "fn send() {} give(exports, table); fn later() { later_on() }";
    let computed_at = |piece: &'static str| {
        move |file: &mut FactsBuilder| {
            keep(file);
            file.declare(
                DeclarationKind::Function,
                "fn later() { later_on() }",
                "later",
            );
            file.gap(DynamicName, piece);
        }
    };
    let told_of = |at: &str, ask: &str, piece| {
        let repository = Repository::default().file(at, "a::b", text, computed_at(piece));
        asked(repository, ask, "ask")
    };
    assert_eq!(told_of("a/b.js", "ask.js", "table"), nothing(DynamicName));
    assert_eq!(
        told_of("a/b.js", "ask.js", "later_on()"),
        nothing(UnresolvedName)
    );
    let elsewhere = Repository::default().file("a/b.js", "a::b", text, |file| {
        keep(file);
        file.gap(GapReason::UnknownReceiver, "table");
    });
    assert_eq!(asked(elsewhere, "ask.js", "ask"), nothing(UnresolvedName));
    // No text of these adds a name to a module.
    assert_eq!(
        told_of("a/b.rs", "ask.rs", "table"),
        nothing(UnresolvedName)
    );

    let graph = Repository::default()
        .file("a/b.js", "a::b", text, computed_at("table"))
        .file("ask.js", "ask", ASK, |file| {
            let send = Target::Path(imported(tree("a::b"), "send"));
            caller(file, ASK, "ask", "send", send);
        })
        .graph();
    let resolution = graph.resolution("ask.js", ASK, "send");
    let [gap] = resolution.gaps.as_slice() else {
        panic!("one gap and not {:?}", resolution.gaps);
    };
    assert_eq!(gap.path, Some(path("a/b.js")));
    let at = graph.offset("a/b.js", "table", "table");
    assert_eq!(gap.site.unwrap().span.start, at);
}

#[test]
fn everything_of_a_file_that_computes_names_leaves_a_doubt_about_every_other_one() {
    let told_with = |computes: bool| {
        Repository::default()
            .file("far.js", "far", "give(exports, table)", |file| {
                if computes {
                    file.gap(GapReason::DynamicName, "table");
                }
            })
            .file("near.js", "near", SEND, |file| {
                file.declare(DeclarationKind::Function, SEND, "send");
            })
            .file("a/b.js", "a::b", "all far; all near;", |file| {
                for (piece, of) in [("all far", "far"), ("all near", "near")] {
                    let import = file.import(piece, None, imported(tree(of), "*"));
                    import.everything = true;
                    import.exported = true;
                }
            })
    };
    let label = "near.js#send()";
    assert_eq!(
        asked(told_with(false), "ask.js", "ask"),
        told(&[&format!("proven {label}")], &[])
    );
    assert_eq!(
        asked(told_with(true), "ask.js", "ask"),
        told(&[&format!("possible {label}")], &[GapReason::DynamicName])
    );
}

#[test]
fn a_name_that_a_file_computes_is_offered_by_the_file_and_declared_nowhere_in_it() {
    let text = "give(exports, table); namespace inner {} fn ask() { send() inner.send() }";
    let graph = Repository::default()
        .file("a/b.ts", "a::b", text, |file| {
            file.gap(GapReason::DynamicName, "table");
            file.declare(DeclarationKind::Module, "namespace inner {}", "inner");
            let ask = "fn ask() { send() inner.send() }";
            file.declare(DeclarationKind::Function, ask, "ask");
            let own = leads_to(tree("a::b"), "send", NameGround::SameModule);
            file.refer(ReferenceRole::Call, "send()", "send", Target::Path(own));
            let inner = imported(tree("a::b::inner"), "send");
            file.refer(
                ReferenceRole::Call,
                "inner.send()",
                "send",
                Target::Path(inner),
            );
        })
        .graph();
    for piece in ["send()", "inner.send()"] {
        let expected = nothing(GapReason::UnresolvedName);
        assert_eq!(graph.told("a/b.ts", piece, "send"), expected, "{piece}");
    }
}
