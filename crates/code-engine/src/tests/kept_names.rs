//! What a module keeps to itself, and who comes to it all the same.

use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, Target, Visibility,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;

use super::support::{
    Repository, Told, a_package, a_root, absolute, caller, imported, path, root, told, tree,
};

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

const IT: &str = "fn ask() { it() }";

/// Where a name leads that a file asks for in a package whose library and whose program stand in one
/// directory, so that both are its module `src`.
///
/// Each of them has a `half`, of which only the library's is public, and an `inner::cut`. The
/// library alone declares `only`, and `third`, which the program takes in from `far`. The files that
/// `holders` names say that `job` is a module of theirs, and `job` says it of `job::deep`.
fn of_two_roots(holders: &[&str], asker: &str, asked: &NamePath) -> Told {
    let mut own = a_package("own", Ecosystem::cargo(), "");
    own.roots = vec![a_root("src", "own")];
    let asks = |file: &mut FactsBuilder, at: &str| {
        if at == asker {
            caller(file, IT, "ask", "it", Target::Path(asked.clone()));
        }
    };
    let inner = "mod inner { fn cut() {} }";
    let library = format!("fn half() {{}} {inner} fn only() {{}} fn third() {{}} {IT}");
    let program = format!("fn half() {{}} {inner} use far::third; {IT}");
    let holds = |file: &mut FactsBuilder, at: &str, half: Visibility| {
        file.declare(DeclarationKind::Function, "fn half() {}", "half")
            .visibility = half;
        file.declare(DeclarationKind::Module, inner, "inner");
        file.declare(DeclarationKind::Function, "fn cut() {}", "cut")
            .module = vec!["inner".to_owned()];
        if holders.contains(&at) {
            file.child(tree("src::job"), Vec::new());
        }
        asks(file, at);
    };
    Repository::default()
        .package(own)
        .file("src/lib.rs", "src", &library, |file| {
            holds(file, "src/lib.rs", Visibility::Public);
            for (piece, name) in [("fn only() {}", "only"), ("fn third() {}", "third")] {
                file.declare(DeclarationKind::Function, piece, name);
            }
        })
        .file("src/main.rs", "src", &program, |file| {
            holds(file, "src/main.rs", Visibility::Private);
            let third = imported(tree("src::far"), "third");
            file.import("use far::third;", Some("third"), third);
        })
        .file("src/far.rs", "src::far", "fn third() {}", |file| {
            file.declare(DeclarationKind::Function, "fn third() {}", "third");
        })
        .file("src/job.rs", "src::job", IT, |file| {
            file.child(tree("src::job::deep"), Vec::new());
            asks(file, "src/job.rs");
        })
        .file("src/job/deep.rs", "src::job::deep", IT, |file| {
            asks(file, "src/job/deep.rs");
        })
        .graph()
        .told(asker, IT, "it")
}

#[test]
fn a_program_and_a_library_of_one_directory_are_two_roots_each_with_its_own_modules() {
    const LIBRARY: &str = "src/lib.rs";
    const PROGRAM: &str = "src/main.rs";
    const JOB: &str = "src/job.rs";
    let proven = |label: &str| told(&[&format!("proven {label}")], &[]);
    let either = || {
        told(
            &["possible src/lib.rs#half()", "possible src/main.rs#half()"],
            &[GapReason::SeveralTargets],
        )
    };
    let from_root = |name: &str| imported(root(""), name);
    let half = || from_root("half");
    let above = || imported(tree("src"), "half");
    let all_above = || leads_to(tree("src"), "half", NameGround::Glob);
    let cut = || imported(root("inner"), "cut");
    let by_package = || imported(absolute("own"), "half");
    let of_program = || proven("src/main.rs#half()");
    let of_library = || proven("src/lib.rs#half()");
    let in_program = &[PROGRAM][..];
    for (holders, asker, asked, expected) in [
        // What only the program takes in asks the program, and what it lacks is not there.
        (in_program, JOB, half(), of_program()),
        (in_program, JOB, above(), of_program()),
        (in_program, JOB, all_above(), of_program()),
        (in_program, "src/job/deep.rs", half(), of_program()),
        (in_program, JOB, cut(), proven("src/main.rs#inner::cut()")),
        (
            in_program,
            JOB,
            from_root("third"),
            proven("src/far.rs#third()"),
        ),
        (
            in_program,
            JOB,
            from_root("only"),
            nothing(GapReason::UnresolvedName),
        ),
        (&[LIBRARY], JOB, half(), of_library()),
        // Compiled into both, or into neither as far as is known.
        (&[LIBRARY, PROGRAM], JOB, half(), either()),
        (&[], JOB, half(), either()),
        // The first file of each is that one alone.
        (&[], PROGRAM, half(), of_program()),
        (&[], LIBRARY, half(), of_library()),
        // By the name of the package a program means the library.
        (&[], PROGRAM, by_package(), of_library()),
    ] {
        let told = of_two_roots(holders, asker, &asked);
        assert_eq!(told, expected, "{asked:?} in {asker} of {holders:?}");
    }
}
