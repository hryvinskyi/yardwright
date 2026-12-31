//! What a change reaches.

use std::cell::Cell;

use yw_code_model::answer::{
    Answer, ChangeKind, Continuation, Found, Impact, PairGround, RelatedTest,
};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::{
    Declaration, DeclarationKind, FileModule, ModuleRef, NameGround, NamePath, Parameter,
    ReferenceRole, SupertypeRole, Target, Visibility,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::interfaces::Side;
use yw_code_model::names::{Ecosystem, Language, RelativePath};
use yw_code_model::reader::{Budget, Observation};
use yw_code_model::snapshot::Revision;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::programs::{
    an_operation, begins, changes, consumers, describing, limits, program, repository, tests, wide,
    with_reader,
};
use super::support::{
    Endless, Ends, Graph, Repository, a_dependency, a_package, a_root, absolute, caller, candidate,
    declared, imported, member, named, namespace, one_of, package_module, path, result_of,
    stands_under, tree,
};
use crate::{Delta, Engine, Limits, impact};

fn reached(before: &Graph, after: &Graph, limits: Limits) -> Answer<Impact> {
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    impact(&before.engine(), &after.engine(), &delta, &limits, None).unwrap()
}

/// The same as whoever asks it has compared the texts of the files that neither state read, and found
/// none that is another one.
fn reached_with_texts_compared(before: &Graph, after: &Graph) -> Answer<Impact> {
    let mut delta = Delta::between(&before.reader, &after.reader).unwrap();
    delta.unread.clear();
    impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap()
}

/// Enough tokens to know a body by.
const LONG: &str = "1 2 3 4 5 6 7 8 9 1 2 3 4 5 6 7 8 9 1 2 3 4 5 6 7 8 9";

#[test]
fn a_method_that_was_renamed_and_moved_is_one_change_with_its_ground() {
    let store =
        |name: &str| format!("type Store\n  fn {name} {{ helper {LONG} }}\nend\nfn helper\n");
    let before = program(&[
        ("shop", &store("open")),
        ("stock", "type Stock\nend"),
        (
            "use",
            "fn asks { shop::Store.open }\ntest fn checks { asks }",
        ),
    ]);
    let moved = format!("type Stock\n  fn unlock {{ helper {LONG} }}\nend");
    let after = program(&[
        ("shop", "type Store\nend\nfn helper"),
        ("stock", &moved),
        (
            "use",
            "fn asks { shop::Store.open }\ntest fn checks { asks }",
        ),
    ]);
    let ran = |graph: &Graph, label: &str, test: &str| Observation {
        target: graph.symbol(label),
        report: Digest::of(b"report"),
        test: Some(test.to_owned()),
        result: TestResult::Passed,
        revision: Revision::parse(&"a".repeat(40)).unwrap(),
    };
    let seen = ran(&before, "src/shop.rs#Store::open()", "suite::opens");
    let before = with_reader(before, |reader| reader.with_observations(vec![seen]));

    let answer = reached(&before, &after, wide());
    let result = &answer.result;
    assert_eq!(
        changes(result),
        [
            "renamed shop#Store::open -> stock#Stock::unlock, the body is the same, the signature is the same"
        ]
    );
    // The callers are those of the old name, and what was called is gone.
    assert_eq!(
        consumers(result),
        [
            "broken before 1 use#asks calls shop#Store::open",
            "before 2 use#checks calls use#asks",
        ]
    );
    // What was seen of the old name is told of the old name only.
    let new = result.changes[0].after.as_ref().unwrap().key();
    let of_new = |test: &RelatedTest| test.of == new;
    assert!(!result.tests.iter().any(of_new));
    assert_eq!(
        tests(&result.nodes, &result.tests),
        [
            "suite::opens ran shop#Store::open",
            "use#checks leads to shop#Store::open",
        ]
    );
}

#[test]
fn a_consumer_three_calls_away_is_reached_step_by_step() {
    let program_of = |body: &str| {
        let text = format!(
            "fn root {{ {body} }}\nfn one {{ root three }}\nfn two {{ one }}\nfn three {{ two }}"
        );
        program(&[("a", &text)])
    };
    let (before, after) = (program_of("1"), program_of("2"));
    let answer = reached(&before, &after, wide());
    assert_eq!(changes(&answer.result), ["body changed a#root -> a#root"]);
    let told = consumers(&answer.result);
    assert_eq!(
        told,
        [
            "before 1 a#one calls a#root",
            "before 2 a#two calls a#one",
            "before 3 a#three calls a#two",
            // Where the circle closes, nothing begins anew.
            "before 4 a#one calls a#three",
        ]
    );
    for one in &answer.result.consumers {
        assert_eq!(one.link.path(), &path("src/a.rs"));
        assert!(!one.link.evidence().is_empty());
        assert!(one.link.at().place.line > 0);
    }
    assert_eq!((answer.stopped(), answer.found()), (None, Found::Yes));

    let shallow = reached(&before, &after, limits(2, 200));
    assert_eq!(consumers(&shallow.result), told[..2]);
    assert_eq!(shallow.stopped(), Some(StopReason::Depth));
    let few = reached(&before, &after, limits(8, 1));
    assert_eq!(consumers(&few.result), told[..1]);
    assert_eq!(few.stopped(), Some(StopReason::Nodes));
    let small = reached(&before, &after, Limits::new(8, 200, 4_500).unwrap());
    assert_eq!(small.stopped(), Some(StopReason::Size));

    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let hasty = |budget: &Ends| {
        let hasty = Engine::new(&before.reader, budget);
        impact(&hasty, &after.engine(), &delta, &wide(), None).unwrap()
    };
    let answer = hasty(&Ends(Cell::new(begins(hasty))));
    assert_eq!(answer.stopped(), Some(StopReason::Time));
    assert_eq!(answer.result.changes.len(), 1);

    // Nobody uses it, and nothing ended the search.
    let alone = |body: &str| program(&[("a", &format!("fn root {{ {body} }}"))]);
    let answer = reached(&alone("1"), &alone("2"), wide());
    assert!(answer.result.consumers.is_empty());
    assert_eq!((answer.stopped(), answer.gaps().len()), (None, 0));
}

#[test]
fn each_change_is_told_as_what_it_is_and_walked_in_the_state_that_knows_it() {
    let before = program(&[
        (
            "a",
            "
            fn gone
            fn header(one)
            fn inside { 1 }
            fn same { 1 }
            ",
        ),
        (
            "b",
            "
            fn b1 { a::gone }
            fn b2 { a::header }
            fn b3 { a::inside }
            fn b4 { a::same }
            fn b5 { a::fresh }
            ",
        ),
    ]);
    let after = program(&[
        (
            "a",
            "
            fn header(one, two)
            fn same { 1 }
            fn inside { 2 }
            fn fresh { 3 }
            ",
        ),
        (
            "b",
            "
            fn b1 { a::gone }
            fn b2 { a::header }
            fn b3 { a::inside }
            fn b4 { a::same }
            fn b5 { a::fresh }
            ",
        ),
    ]);
    let answer = reached(&before, &after, wide());
    let mut told = changes(&answer.result);
    told.sort();
    assert_eq!(
        told,
        [
            "added a#fresh",
            "body changed a#inside -> a#inside",
            "removed a#gone",
            "signature changed a#header -> a#header",
        ]
    );
    assert_eq!(
        consumers(&answer.result),
        [
            "broken before 1 b#b1 calls a#gone",
            "before 1 b#b2 calls a#header",
            "before 1 b#b3 calls a#inside",
            "after 1 b#b5 calls a#fresh",
        ]
    );
}

#[test]
fn a_use_is_broken_only_while_it_stands_and_leads_to_nothing() {
    let user = "
        fn stale { shop::send }
        fn updated { shop::send }
        fn mixed { shop::keep shop::send }
        fn dropped { shop::send }
        fn halved { shop::send shop::send }
    ";
    let before = program(&[("shop", "fn send\nfn keep"), ("use", user)]);
    let after = program(&[
        ("shop", "fn deliver { 1 }\nfn keep"),
        (
            "use",
            "
            fn added { shop::keep }
            fn halved { shop::send shop::deliver }
            fn mixed { shop::send shop::keep }
            fn stale { shop::send }
            fn updated { shop::deliver }
            ",
        ),
    ]);
    let answer = reached(&before, &after, wide());
    let of_send = |line: &String| line.ends_with("shop#send");
    let told: Vec<String> = consumers(&answer.result)
        .into_iter()
        .filter(of_send)
        .collect();
    assert_eq!(
        told,
        [
            "broken before 1 use#stale calls shop#send",
            "broken before 1 use#mixed calls shop#send",
            "broken before 1 use#halved calls shop#send",
            "before 1 use#updated calls shop#send",
            "before 1 use#dropped calls shop#send",
            "before 1 use#halved calls shop#send",
        ]
    );
}

#[test]
fn a_changed_implementation_reaches_who_calls_its_contract() {
    let text = |body: &str| {
        format!(
            "
            trait Transport
              fn send
            end
            type Client
            end
            type Other
            end
            block Client : Transport
              fn send {{ {body} }}
            end
            block Other : Transport
              fn send
            end
            fn run {{ Transport.send }}
            "
        )
    };
    let (before, after) = (program(&[("a", &text("1"))]), program(&[("a", &text("2"))]));
    let answer = reached(&before, &after, wide());
    assert_eq!(
        consumers(&answer.result),
        [
            "before 1 a#<Client as Transport>::send implements a#Transport::send",
            "before 2 a#run calls a#Transport::send",
        ]
    );
    assert!(answer.result.implementations.is_empty());

    // What fulfils a contract has to follow it.
    let contract = |header: &str| {
        let text = text("1").replacen("fn send", &format!("fn send({header})"), 1);
        program(&[("a", &text)])
    };
    let answer = reached(&contract("one"), &contract("two"), wide());
    assert_eq!(answer.result.implementations.len(), 2);
}

#[test]
fn a_change_of_no_definition_is_told_by_its_file() {
    let passes = |name: &str| {
        super::support::Repository::default()
            .file("lib/index.ts", "lib", "import", |file| {
                let to = super::support::imported(super::support::tree("lib::send"), name);
                file.import("import", Some("post"), to).exported = true;
            })
            .graph()
    };
    let answer = reached(&passes("send"), &passes("deliver"), wide());
    assert_eq!(
        changes(&answer.result),
        ["configuration changed lib/index.ts"]
    );

    let runs = |word: &str| program(&[("a", &format!("fn send\nfn keep\ntop {word}"))]);
    let answer = reached(&runs("send"), &runs("keep"), wide());
    assert_eq!(changes(&answer.result), ["body changed src/a.rs"]);

    let answer = reached(&runs("send keep"), &runs("keep send"), wide());
    assert_eq!(changes(&answer.result), ["body changed src/a.rs"]);

    let answer = reached(&runs("send"), &runs("send"), wide());
    assert_eq!((answer.found(), answer.gaps().len()), (Found::No, 0));

    // It stands elsewhere now, and so does what says the type of its receiver.
    let stands = |text: &str| {
        Repository::default()
            .file("src/a.rs", "src::a", text, |file| {
                let queue = TermKind::ValueOf(imported(tree("src::queue"), "queue"));
                let queue = Term::new(queue, Some(file.span("queue")), Origin::Declared);
                let run = member(queue, "run");
                file.refer(ReferenceRole::Call, "queue.run()", "run", run);
            })
            .graph()
    };
    let (before, after) = (stands("queue.run()"), stands("// one\nqueue.run()"));
    let answer = reached(&before, &after, wide());
    assert_eq!(changes(&answer.result), Vec::<String>::new());
}

/// A file whose definitions have the same text in every state: `f` takes an `At` and calls what is named
/// here, each name with the module that the file has it from, and `g` calls `f`.
fn with_names_from(own: &str, at: &str, called: &[(&str, &str)], before: &str) -> Repository {
    let text = format!("{before}fn f(one: At) {{ go(); stop() }} fn g() {{ f() }}");
    let module = own.replace('/', "::");
    Repository::default().file(&format!("{own}.rs"), &module, &text, |file| {
        let at = imported(tree(at), "At");
        let term = TermKind::Named {
            path: at.clone(),
            arguments: Vec::new(),
        };
        let term = Term::new(term, Some(file.span("At")), Origin::Declared);
        let f = file.declare(
            DeclarationKind::Function,
            "fn f(one: At) { go(); stop() }",
            "f",
        );
        f.result = declared(TermKind::Null);
        f.parameters = vec![Parameter {
            name: "one".to_owned(),
            term,
        }];
        file.refer(ReferenceRole::Type, "one: At", "At", Target::Path(at));
        for (name, from) in called {
            let to = Target::Path(imported(tree(from), name));
            file.refer(ReferenceRole::Call, &format!("{name}()"), name, to);
        }
        let f = Target::Path(imported(tree(&module), "f"));
        caller(file, "fn g() { f() }", "g", "f", f);
    })
}

#[test]
fn a_definition_has_changed_when_a_name_in_it_leads_elsewhere_though_its_text_is_the_same() {
    let from = |at: &str, go: &str| {
        let called = [("go", go), ("stop", "src::a")];
        with_names_from("src/f", at, &called, "").graph()
    };
    let answer = |before: &Graph, after: &Graph| {
        let answer = reached(before, after, wide());
        (changes(&answer.result), consumers(&answer.result))
    };
    let told = [
        answer(&from("src::a", "src::a"), &from("src::b", "src::a")),
        answer(&from("src::a", "src::a"), &from("src::a", "src::b")),
        answer(&from("src::a", "src::a"), &from("src::b", "src::b")),
        // Only the places are others, and the order in which the names stand.
        answer(
            &from("src::a", "src::a"),
            &with_names_from(
                "src/f",
                "src::a",
                &[("stop", "src::a"), ("go", "src::a")],
                "// one\n",
            )
            .graph(),
        ),
    ];
    let signature = "signature changed f#f -> f#f; At leads elsewhere now";
    let body = "body changed f#f -> f#f; go leads elsewhere now";
    let used = || vec!["before 1 f#g calls f#f".to_owned()];
    assert_eq!(
        told,
        [
            (vec![signature.to_owned()], used()),
            (vec![body.to_owned()], used()),
            (vec![signature.to_owned()], used()),
            (Vec::new(), Vec::new()),
        ]
    );
}

#[test]
fn a_definition_is_the_same_while_its_names_lead_by_another_path_to_what_they_did() {
    // `f` takes an `At`, which one module has, others pass on, and a package has too. Its file may take in
    // another module as a whole.
    let state = |home: &str, (at, star): (NamePath, Option<ModuleRef>)| {
        let mut app = a_package("acme-app", Ecosystem::cargo(), "");
        app.roots = vec![a_root("src", "acme_app")];
        app.dependencies = vec![a_dependency("wire", &[])];
        let passes_on = |file: &mut FactsBuilder, piece: &str, from: ModuleRef| {
            file.import(piece, Some("At"), imported(from, "At"))
                .exported = true;
        };
        let own = "fn f(one: At) {}";
        Repository::default()
            .package(app)
            .file("src/f.rs", "src::f", own, |file| {
                file.declare(DeclarationKind::Function, own, "f").parameters = vec![Parameter {
                    name: "one".to_owned(),
                    term: named(at.clone()),
                }];
                file.refer(ReferenceRole::Type, own, "At", Target::Path(at));
                if let Some(star) = star {
                    file.import(own, None, imported(star, "*")).everything = true;
                }
            })
            .file(
                &format!("{}.rs", home.replace("::", "/")),
                home,
                "struct At {}",
                |file| {
                    file.declare(DeclarationKind::Type, "struct At {}", "At");
                },
            )
            .file("src/other.rs", "src::other", "struct At { on }", |file| {
                file.declare(DeclarationKind::Type, "struct At { on }", "At");
            })
            .file("src/api.rs", "src::api", "pub use home::At;", |file| {
                passes_on(file, "pub use home::At;", tree(home));
            })
            .file("src/far.rs", "src::far", "pub use wire::At;", |file| {
                passes_on(file, "pub use wire::At;", absolute("wire"));
            })
            .file(
                "src/two.rs",
                "src::two",
                "pub use home::At; pub use other::At;",
                |file| {
                    passes_on(file, "pub use home::At;", tree(home));
                    passes_on(file, "pub use other::At;", tree("src::other"));
                },
            )
            .graph()
    };
    let became = |before: &Graph, after: &Graph| {
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let delta = delta.with_renamed(&path("src/model.rs"), &path("src/stock.rs"));
        let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
        let mut told = changes(&answer.result);
        told.retain(|one| one.contains("f#f"));
        told
    };
    let from = |at: ModuleRef| (imported(at, "At"), None);
    // The module that is taken in as a whole may have what the path of the import begins with.
    let beside = |star: ModuleRef, begins: ModuleRef, at: ModuleRef| {
        let path = one_of(vec![
            candidate(begins, "At", NameGround::Glob, 0),
            candidate(at, "At", NameGround::Import, 1),
        ]);
        (path, Some(star))
    };
    let from_model = |at: ModuleRef| {
        let before = state("src::model", from(tree("src::model")));
        became(&before, &state("src::model", from(at)))
    };
    let from_wire = |at: (NamePath, Option<ModuleRef>)| {
        let before = state("src::model", from(absolute("wire")));
        became(&before, &state("src::model", at))
    };
    let from_library = |at: (NamePath, Option<ModuleRef>)| {
        let before = state("src::model", from(package_module("std", "fs")));
        became(&before, &state("src::model", at))
    };
    let in_library = || package_module("std", "fs");
    let moved = became(
        &state("src::model", from(tree("src::model"))),
        &state("src::stock", from(tree("src::stock"))),
    );
    let same = [
        from_model(tree("src::api")),
        moved,
        from_wire(from(tree("src::far"))),
        from_wire(beside(
            absolute("wire::prelude"),
            absolute("wire::prelude::wire"),
            absolute("wire"),
        )),
        from_library(beside(
            tree("src::other"),
            tree("src::other::std::fs"),
            in_library(),
        )),
        from_library(beside(
            package_module("std", "io::prelude"),
            package_module("std", "io::prelude::std::fs"),
            in_library(),
        )),
    ];
    assert_eq!(same, [const { Vec::<String>::new() }; 6]);

    // Another definition, none, one of two, and the same name in another module of the package and of the
    // library of the language.
    let elsewhere = [
        from_model(tree("src::other")),
        from_model(tree("src::gone")),
        from_model(tree("src::two")),
        from_wire(from(absolute("wire::other"))),
        from_library(from(package_module("std", "io"))),
    ];
    let told = vec!["signature changed f#f -> f#f; At leads elsewhere now".to_owned()];
    assert_eq!(elsewhere, [(); 5].map(|()| told.clone()));
}

#[test]
fn a_name_for_a_whole_module_is_the_same_while_it_leads_to_that_module() {
    // `f` calls `run` of a module that its file has as `q`.
    let state = |home: &str, module: ModuleRef, name: &str| {
        let mut app = a_package("acme-app", Ecosystem::python(), "");
        app.roots = vec![a_root("", "")];
        let text = "def f(): q.run()";
        let q = NamePath {
            written: "q".to_owned(),
            ..imported(module, name)
        };
        let run = "def run(): pass";
        let runs = |file: &mut FactsBuilder| {
            file.declare(DeclarationKind::Function, run, "run");
        };
        Repository::default()
            .package(app)
            .file("pkg/__init__.py", "pkg", "", |_| {})
            .file("pkg/f.py", "pkg::f", text, |file| {
                let of = declared(TermKind::ValueOf(q.clone()));
                caller(file, text, "f", "run", member(of, "run"));
                file.refer(ReferenceRole::Value, "q.run()", "q", Target::Path(q));
            })
            .file(
                &format!("pkg/{home}.py"),
                &format!("pkg::{home}"),
                run,
                runs,
            )
            .file("pkg/other.py", "pkg::other", run, runs)
            .graph()
    };
    let became = |after: Graph| {
        let before = state("q", tree("pkg"), "q");
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let delta = delta.with_renamed(&path("pkg/q.py"), &path("pkg/stock.py"));
        let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
        let mut told = answer.result.changes;
        told.retain(|one| one.after.as_ref().is_some_and(|one| one.qualified == "f"));
        let told = told.into_iter().map(|one| (one.kind, one.detail));
        told.collect::<Vec<_>>()
    };
    let elsewhere = "q and 1 more lead elsewhere now".to_owned();
    assert_eq!(
        [
            ("by another path", became(state("q", absolute("pkg"), "q"))),
            (
                "under another name",
                became(state("stock", tree("pkg"), "stock"))
            ),
            ("another one", became(state("q", tree("pkg"), "other"))),
        ],
        [
            ("by another path", Vec::new()),
            ("under another name", Vec::new()),
            ("another one", vec![(ChangeKind::Body, Some(elsewhere))]),
        ]
    );
}

#[test]
fn another_module_that_is_taken_in_as_a_whole_changes_a_name_only_when_it_may_have_it() {
    let text = "fn f() { go() }";
    let taking_in = |stars: &[ModuleRef], is_of_the_language: bool| {
        let stars = stars.iter().cloned();
        let stars = stars.map(|star| candidate(star, "go", NameGround::Glob, 0));
        let ambient = candidate(tree("lib"), "go", NameGround::Ambient, 1);
        let ambient = is_of_the_language.then_some(ambient);
        let go = Target::Path(one_of(stars.chain(ambient).collect()));
        let has_it = |file: &mut FactsBuilder| {
            file.declare(DeclarationKind::Function, "fn go() {}", "go");
        };
        let mut app = a_package("acme-app", Ecosystem::cargo(), "");
        app.roots = vec![a_root("src", "acme_app")];
        app.dependencies = vec![a_dependency("wire", &[])];
        Repository::default()
            .package(app)
            .file("src/f.rs", "src::f", text, |file| {
                caller(file, text, "f", "go", go);
            })
            .file("src/a.rs", "src::a", "fn go() {}", has_it)
            .file("src/b.rs", "src::b", "fn go() {}", has_it)
            .file("src/lacks.rs", "src::lacks", "", |_| {})
            .graph()
    };
    let rows = [
        ("one without the name", "src::a", tree("src::lacks"), false),
        (
            "one without a name that leads nowhere",
            "src::gone",
            tree("src::lacks"),
            false,
        ),
        ("one that has it too", "src::a", tree("src::b"), false),
        (
            "one of a package that is not here",
            "src::a",
            absolute("wire"),
            false,
        ),
        (
            "the same beside a name of the language",
            "src::gone",
            absolute("wire"),
            true,
        ),
    ];
    let told = rows.map(|(what, first, more, is_of_the_language)| {
        let before = taking_in(&[tree(first)], is_of_the_language);
        let after = taking_in(&[tree(first), more], is_of_the_language);
        (what, changes(&reached(&before, &after, wide()).result))
    });
    let changed = || vec!["body changed f#f -> f#f; go leads elsewhere now".to_owned()];
    assert_eq!(
        told,
        [
            ("one without the name", Vec::new()),
            ("one without a name that leads nowhere", Vec::new()),
            ("one that has it too", changed()),
            ("one of a package that is not here", changed()),
            ("the same beside a name of the language", Vec::new()),
        ]
    );
}

#[test]
fn a_name_that_leads_nowhere_changes_with_the_module_that_may_have_it() {
    let text = "def f(): sqrt()";
    let taking_in = |star: ModuleRef| {
        let sqrt = candidate(star, "sqrt", NameGround::Glob, 0);
        Repository::default()
            .file("calc.py", "calc", text, |file| {
                caller(file, text, "f", "sqrt", Target::Path(one_of(vec![sqrt])));
            })
            .file("lacks.py", "lacks", "", |_| {})
            .file("empty.py", "empty", "", |_| {})
            .graph()
    };
    let told = [
        (absolute("math"), absolute("cmath")),
        (absolute("math"), absolute("math")),
        (tree("lacks"), tree("empty")),
    ]
    .map(|(star, now)| changes(&reached(&taking_in(star), &taking_in(now), wide()).result));
    let changed = "body changed calc.py#f -> calc.py#f; sqrt leads elsewhere now";
    let changed = vec![changed.to_owned()];
    assert_eq!(told, [changed, Vec::new(), Vec::new()]);
}

/// What became of the definitions of one file that Git knows as renamed, with others that are too.
fn told_of_moved(
    (before, after): (&Graph, &Graph),
    renamed: &[(&str, &str)],
) -> Vec<(String, ChangeKind, Option<String>)> {
    let mut delta = Delta::between(&before.reader, &after.reader).unwrap();
    for (old, new) in renamed {
        delta = delta.with_renamed(&path(old), &path(new));
    }
    let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
    let own = path(renamed[0].1);
    let told = answer.result.changes.into_iter();
    let told = told.filter_map(|one| {
        let after = one.after.filter(|after| after.path == own)?;
        Some((after.qualified, one.kind, one.detail))
    });
    told.collect()
}

#[test]
fn a_file_that_moved_names_what_moved_with_it_as_it_did_before_and_nothing_that_stayed() {
    // `f` takes an `At` of the module beside its own.
    let state = |own: &str, go: &str, near: &[(&str, &str)]| {
        let module = own.replace('/', "::");
        let called = [("go", go), ("stop", "src::a")];
        let all = with_names_from(&format!("{own}/f"), &format!("{module}::near"), &called, "");
        let near = near.iter().fold(all, |all, (at, text)| {
            let module = format!("{}::near", at.replace('/', "::"));
            all.file(&format!("{at}/near.rs"), &module, text, |file| {
                file.declare(DeclarationKind::Type, text, "At");
            })
        });
        near.graph()
    };
    let own = ("src/old/f.rs", "src/new/f.rs");
    let beside = ("src/old/near.rs", "src/new/near.rs");
    let (old, new) = (("src/old", "struct At;"), ("src/new", "struct At;"));
    let another = ("src/new", "struct At { on }");
    let before = state("src/old", "src::a", &[old]);
    let unknown = state("src/old", "src::a", &[]);
    // It stands beside the file, in a format that nothing reads as code.
    let unread = |own: &str, at: &str| {
        let module = FileModule::Tree(vec!["near".to_owned()]);
        let near = FactsBuilder::new(Language::text(), module, "");
        let own = with_names_from(
            &format!("{own}/f"),
            &format!("{}::near", own.replace('/', "::")),
            &[("go", "src::a"), ("stop", "src::a")],
            "",
        );
        own.facts(at, "", near.build().unwrap()).graph()
    };
    let at_first = unread("src/old", "src/old/near.data");
    let after = |go: &str, near: &[(&str, &str)]| state("src/new", go, near);
    let moved = |name: &str| (name.to_owned(), ChangeKind::Moved, None);
    let changed = |kind, name: &str| {
        let detail = Some(format!("{name} leads elsewhere now"));
        vec![("f".to_owned(), kind, detail), moved("g")]
    };
    assert_eq!(
        [
            (
                "it moved along",
                told_of_moved((&before, &after("src::a", &[new])), &[own, beside]),
            ),
            (
                "another name leads elsewhere",
                told_of_moved((&before, &after("src::b", &[new])), &[own, beside]),
            ),
            (
                "it stayed",
                told_of_moved((&before, &after("src::a", &[old])), &[own]),
            ),
            (
                "it stayed, and another one is there",
                told_of_moved((&before, &after("src::a", &[old, another])), &[own]),
            ),
            (
                "nobody knew it, and nobody does",
                told_of_moved((&unknown, &after("src::a", &[])), &[own]),
            ),
            (
                "nothing reads it, and it moved along",
                told_of_moved(
                    (&at_first, &unread("src/new", "src/new/near.data")),
                    &[own, ("src/old/near.data", "src/new/near.data")],
                ),
            ),
            (
                "nothing reads it, and it stayed",
                told_of_moved((&at_first, &unread("src/new", "src/old/near.data")), &[own],),
            ),
            (
                "nothing reads its directory, and that stayed",
                told_of_moved(
                    (
                        &unread("src/old", "src/old/near/first.data"),
                        &unread("src/new", "src/old/near/first.data"),
                    ),
                    &[own],
                ),
            ),
        ],
        [
            ("it moved along", vec![moved("f"), moved("g")]),
            (
                "another name leads elsewhere",
                changed(ChangeKind::Body, "go")
            ),
            ("it stayed", changed(ChangeKind::Signature, "At")),
            (
                "it stayed, and another one is there",
                changed(ChangeKind::Signature, "At")
            ),
            (
                "nobody knew it, and nobody does",
                vec![moved("f"), moved("g")]
            ),
            (
                "nothing reads it, and it moved along",
                vec![moved("f"), moved("g")]
            ),
            (
                "nothing reads it, and it stayed",
                changed(ChangeKind::Signature, "At")
            ),
            (
                "nothing reads its directory, and that stayed",
                changed(ChangeKind::Signature, "At")
            ),
        ]
    );
}

#[test]
fn a_file_of_another_namespace_now_loses_what_stayed_in_the_old_one() {
    // `near` is looked for in the namespace of the file, and then among the names of none.
    let state = |own: &str, near: &[&str]| {
        let text = "function f() { near(); }";
        let all = Repository::default().file(&format!("{own}/f.php"), own, text, |file| {
            let to = one_of(vec![
                candidate(namespace(own), "near", NameGround::SameModule, 0),
                candidate(namespace(""), "near", NameGround::Ambient, 1),
            ]);
            caller(file, text, "f", "near", Target::Path(to));
        });
        let near = near.iter().fold(all, |all, at| {
            let text = "function near() {}";
            all.file(&format!("{at}/near.php"), at, text, |file| {
                file.declare(DeclarationKind::Function, text, "near");
            })
        });
        near.graph()
    };
    let own = ("old/f.php", "new/f.php");
    let beside = ("old/near.php", "new/near.php");
    let moved = || vec![("f".to_owned(), ChangeKind::Moved, None)];
    let elsewhere = Some("near leads elsewhere now".to_owned());
    assert_eq!(
        [
            (
                "it moved along",
                told_of_moved(
                    (&state("old", &["old"]), &state("new", &["new"])),
                    &[own, beside]
                ),
            ),
            (
                "it stayed",
                told_of_moved((&state("old", &["old"]), &state("new", &["old"])), &[own]),
            ),
            (
                "no file has it, as a function of the language",
                told_of_moved((&state("old", &[]), &state("new", &[])), &[own]),
            ),
        ],
        [
            ("it moved along", moved()),
            (
                "it stayed",
                vec![("f".to_owned(), ChangeKind::Body, elsewhere)]
            ),
            ("no file has it, as a function of the language", moved()),
        ]
    );
}

#[test]
fn who_uses_a_member_of_a_block_is_told_when_the_block_is_of_another_type_or_contract_now() {
    let kinds = "type At\nend\ntrait Runs\n  fn run\nend";
    let told = |before: &str, after: &str| {
        let state = |block: &str| {
            program(&[
                ("a", kinds),
                ("b", kinds),
                ("w", &format!("{block}\n  fn run\nend")),
                ("u", "fn user { a::At.run }"),
            ])
        };
        let answer = reached(&state(before), &state(after), wide());
        let mut used = consumers(&answer.result);
        used.retain(|one| one.contains("u#user calls w#"));
        used
    };
    // What stands in brackets belongs to the text of the block, and the path of its type does not.
    assert_eq!(
        [
            (
                "its type leads elsewhere",
                told("block a::At(x)", "block b::At(x)")
            ),
            (
                "its text names another type",
                told("block a::At(x)", "block b::At(y)")
            ),
            (
                "its text names another contract",
                told("block a::At : a::Runs", "block a::At : b::Runs")
            ),
        ],
        [
            (
                "its type leads elsewhere",
                vec!["broken before 1 u#user calls w#At::run".to_owned()]
            ),
            (
                "its text names another type",
                vec!["broken before 1 u#user calls w#At::run".to_owned()]
            ),
            (
                "its text names another contract",
                vec!["before 1 u#user calls w#<At as Runs>::run".to_owned()]
            ),
        ]
    );
}

#[test]
fn every_type_that_a_declaration_states_is_a_part_of_its_signature() {
    /// Writes a type into one of the places that a declaration has for them.
    type State = fn(&mut Declaration, NamePath);

    let of_a_type: [(&str, State); 3] = [
        ("a parameter", |one, at| {
            one.parameters = vec![Parameter {
                name: "one".to_owned(),
                term: named(at),
            }];
        }),
        ("the result", |one, at| one.result = result_of(at)),
        ("what it stands under", |one, at| {
            stands_under(one, SupertypeRole::Extends, at);
        }),
    ];
    let of_a_block: [(&str, State); 2] = [
        ("the type of a block", |one, at| one.target = Some(at)),
        ("the contract of a block", |one, at| {
            one.target = Some(imported(tree("src::a"), "Own"));
            one.contract = Some(at);
        }),
    ];
    let of_a_type = of_a_type.map(|(what, state)| (what, DeclarationKind::Type, state));
    let of_a_block = of_a_block.map(|(what, state)| (what, DeclarationKind::Implementation, state));
    let rows: Vec<_> = of_a_type.into_iter().chain(of_a_block).collect();
    let told = rows.iter().map(|(what, kind, state)| {
        let from = |module: &str| {
            Repository::default()
                .file("src/own.rs", "src::own", "Own", |file| {
                    let own = file.declare(*kind, "Own", "Own");
                    own.result = declared(TermKind::Null);
                    state(own, imported(tree(module), "At"));
                })
                .graph()
        };
        let answer = reached(&from("src::a"), &from("src::b"), wide());
        let told = answer.result.changes.into_iter();
        (*what, told.map(|one| (one.kind, one.detail)).collect())
    });
    let expected = rows.iter().map(|(what, _, _)| {
        let detail = Some("At leads elsewhere now".to_owned());
        (*what, vec![(ChangeKind::Signature, detail)])
    });
    assert_eq!(told.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
}

#[test]
fn a_changed_file_that_was_not_read_whole_leaves_the_answer_open() {
    let broken = |content: &[u8]| {
        let graph = program(&[("a", "fn send")]);
        with_reader(graph, |reader| {
            let at = path("src/a.rs");
            let gap = Gap {
                path: Some(at.clone()),
                ..Gap::new(GapReason::GrammarError)
            };
            reader
                .with_content(&at, Digest::of(content))
                .with_gaps(vec![gap])
        })
    };
    let answer = reached(&broken(b"one"), &broken(b"two"), wide());
    assert_eq!(answer.found(), Found::Incomplete);
    assert_eq!(answer.gaps()[0].reason, GapReason::GrammarError);
}

#[test]
fn a_changed_file_that_nothing_reads_leaves_the_answer_open() {
    let with = |word: &str| {
        let files = repository(&[("a", "fn send")]);
        files
            .file("conf/app.yaml", "conf::app", word, |file| file.word(word))
            .graph()
    };
    let answer = reached(&with("one"), &with("two"), wide());
    assert_eq!(answer.found(), Found::Incomplete);
    let told: Vec<_> = answer.gaps().iter().map(|gap| gap.reason).collect();
    assert_eq!(told, [GapReason::UnknownLanguage]);
    assert_eq!(answer.gaps()[0].path, Some(path("conf/app.yaml")));
    let detail = answer.gaps()[0].detail.as_deref();
    assert_eq!(detail, Some("nothing reads the file"));

    let document = |word: &str| {
        let facts = vec![an_operation(Side::Unstated, "conf/app.yaml", None)];
        describing(with(word), facts)
    };
    let answer = reached(&document("one"), &document("two"), wide());
    let detail = answer.gaps()[0].detail.as_deref();
    assert_eq!(
        detail,
        Some("of this document only the operations are read")
    );
}

#[test]
fn a_file_that_moved_unchanged_takes_its_definitions_along() {
    let text = "type Store\n  fn open\nend\nfn helper";
    let holding = |name: &str| {
        let graph = program(&[(name, text), ("b", "fn asks { a::helper }")]);
        let at = path(&format!("src/{name}.rs"));
        with_reader(graph, |reader| reader.with_content(&at, Digest::of(b"one")))
    };
    let (before, after) = (holding("a"), holding("c"));
    let answer = reached(&before, &after, wide());
    // A member goes with its type and is no change of its own.
    assert_eq!(answer.result.changes.len(), 2);
    for change in &answer.result.changes {
        assert_eq!(change.kind, ChangeKind::Moved);
        assert!(change.grounds.contains(&PairGround::FileRenamed));
    }
    assert_eq!(
        consumers(&answer.result),
        ["broken before 1 b#asks calls a#helper"]
    );
}

/// What is not known, each with the file that it is said of.
fn doubts(answer: &Answer<Impact>) -> Vec<(GapReason, Option<RelativePath>)> {
    let gaps = answer.gaps().iter();
    gaps.map(|gap| (gap.reason, gap.path.clone())).collect()
}

#[test]
fn a_definition_that_others_may_name_now_or_not_any_more_is_another_one_for_them() {
    use Visibility::{Package, Private, Public};

    let start = || Target::Path(imported(tree("src::queue"), "start"));
    let state = |visibility: Visibility, header: &str| {
        let queue = "fn start() {} fn own() { start() }";
        let relay = "fn relay() { start() }";
        Repository::default()
            .file("src/queue.rs", "src::queue", queue, |file| {
                let one = file.declare(DeclarationKind::Function, "fn start() {}", "start");
                one.visibility = visibility;
                one.signature = Digest::of(header.as_bytes());
                caller(file, "fn own() { start() }", "own", "start", start());
            })
            .file("src/relay.rs", "src::relay", relay, |file| {
                caller(file, relay, "relay", "start", start());
            })
            .graph()
    };
    let told = [
        ((Public, "one"), (Private, "one")),
        // Where the header says it too, the use is broken all the same.
        ((Package, "one"), (Private, "two")),
        ((Public, "one"), (Package, "one")),
        ((Private, "one"), (Public, "one")),
    ]
    .map(|(before, after)| {
        let answer = reached(&state(before.0, before.1), &state(after.0, after.1), wide());
        (changes(&answer.result), consumers(&answer.result))
    });
    let expected = [
        vec![
            "broken before 1 relay#relay calls queue#start",
            "before 1 queue#own calls queue#start",
        ],
        vec![
            "broken before 1 relay#relay calls queue#start",
            "before 1 queue#own calls queue#start",
        ],
        vec![
            "before 1 queue#own calls queue#start",
            "before 1 relay#relay calls queue#start",
        ],
        vec!["before 1 queue#own calls queue#start"],
    ]
    .map(|consumers| {
        let change = "signature changed queue#start -> queue#start".to_owned();
        let consumers = consumers.into_iter().map(str::to_owned);
        (vec![change], consumers.collect::<Vec<_>>())
    });
    assert_eq!(told, expected);
}

#[test]
fn a_use_is_not_broken_where_a_macro_may_declare_what_it_names() {
    let relay = ("relay", "fn relay { queue::start }");
    let deep = ("deep", "fn start");
    let with_macro = |files: &[(&str, &str)]| {
        let queue = "make!()";
        repository(files)
            .file("src/queue.rs", "src::queue", queue, |file| {
                let make = Target::Path(imported(tree("src::macros"), "make"));
                file.refer(ReferenceRole::Macro, queue, "make", make);
            })
            .graph()
    };
    let told = [
        (
            program(&[relay, ("queue", "fn start")]),
            with_macro(&[relay]),
        ),
        // Nobody passes the name on any more, and the definition is as it was.
        (
            program(&[relay, deep, ("queue", "pass start = deep::start")]),
            with_macro(&[relay, deep]),
        ),
    ]
    .map(|(before, after)| {
        let answer = reached(&before, &after, wide());
        let at_the_use = (GapReason::MacroCall, Some(path("src/relay.rs")));
        let is_said = doubts(&answer).contains(&at_the_use);
        (consumers(&answer.result), is_said)
    });
    let expected = ["queue", "deep"].map(|holder| {
        let used = format!("before 1 relay#relay calls {holder}#start");
        (vec![used], true)
    });
    assert_eq!(told, expected);
}

/// The graph of a state that does not hold a file, because it is too large to be read.
fn without(graph: Graph, unread: &str) -> Graph {
    let gap = Gap {
        path: Some(path(unread)),
        ..Gap::new(GapReason::FileTooLarge)
    };
    with_reader(graph, |reader| reader.with_gaps(vec![gap]))
}

#[test]
fn a_use_is_broken_only_when_no_file_that_changed_may_hold_what_it_names_unread() {
    /// What else a state has beside the use and the file that it led to.
    type Beside = fn(Repository) -> Graph;

    // The text is not read to its end, and of what stands there only a word is known.
    fn partly(all: Repository, at: &str, word: &str) -> Repository {
        all.file(at, "src::other", "???", |file| {
            file.gap(GapReason::GrammarError, "???");
            file.word(word);
        })
    }
    // Nothing reads the language of the file.
    fn text(all: Repository, at: &str, state: fn(&mut FactsBuilder)) -> Repository {
        let module = FileModule::Tree(vec!["other".to_owned()]);
        let mut file = FactsBuilder::new(Language::text(), module, "text");
        state(&mut file);
        all.facts(at, "text", file.build().unwrap())
    }
    fn known(all: Repository, at: &str) -> Repository {
        all.file(at, "src::known", "", |_| {})
    }

    let nothing: Beside = Repository::graph;
    let unread: Beside = |all| without(all.graph(), "src/other.rs");
    let rows: [(&str, Beside, Beside, bool); 13] = [
        ("nothing", nothing, nothing, true),
        ("a new file that is not read", nothing, unread, false),
        ("one that neither state read", unread, unread, false),
        (
            "a file with another text",
            |all| all.file("src/other.rs", "src::other", "", |_| {}).graph(),
            |all| partly(all, "src/other.rs", "start").graph(),
            false,
        ),
        (
            "one with the same text",
            |all| partly(all, "src/other.rs", "start").graph(),
            |all| partly(all, "src/other.rs", "start").graph(),
            true,
        ),
        (
            "one of a language that cannot hold it",
            nothing,
            |all| partly(all, "src/other.php", "start").graph(),
            true,
        ),
        (
            "one of no language, with the name",
            nothing,
            |all| text(all, "tasks", |file| file.word("start")).graph(),
            false,
        ),
        (
            "one of no language, without the name",
            nothing,
            |all| text(all, "tasks", |file| file.word("stop")).graph(),
            true,
        ),
        (
            "one of no language, of which the words are not known",
            nothing,
            |all| text(all, "tasks", FactsBuilder::without_words).graph(),
            false,
        ),
        (
            "one of a format without code, with the name",
            nothing,
            |all| text(all, "CHANGELOG.md", |file| file.word("start")).graph(),
            true,
        ),
        (
            "one of such a format that neither state read",
            |all| without(all.graph(), "data/rows.sql"),
            |all| without(all.graph(), "data/rows.sql"),
            true,
        ),
        (
            "one that is called like those of another language",
            |all| without(known(all, "src/known.php").graph(), "src/other.php"),
            |all| without(known(all, "src/known.php").graph(), "src/other.php"),
            true,
        ),
        (
            "one that is called like those of no language",
            |all| without(text(all, "known.tpl", |_| {}).graph(), "other.tpl"),
            |all| without(text(all, "known.tpl", |_| {}).graph(), "other.tpl"),
            false,
        ),
    ];
    let relay = ("relay", "fn relay { queue::start }");
    let told = rows.map(|(what, before, after, _)| {
        let before = before(repository(&[relay, ("queue", "fn start")]));
        let after = after(repository(&[relay, ("queue", "")]));
        let answer = reached(&before, &after, wide());
        (what, consumers(&answer.result))
    });
    let expected = rows.map(|(what, _, _, is_broken)| {
        let broken = if is_broken { "broken " } else { "" };
        let used = format!("{broken}before 1 relay#relay calls queue#start");
        (what, vec![used])
    });
    assert_eq!(told, expected);
}

#[test]
fn a_use_is_not_broken_where_a_macro_elsewhere_is_given_the_name_of_its_target_or_of_the_type() {
    let relay = ("relay", "fn relay { queue::Queue.run }");
    let before = |more: fn(Repository) -> Repository| {
        let queue = "type Queue\n  fn run\nend";
        more(repository(&[relay, ("queue", queue)])).graph()
    };
    let after = |more: fn(Repository) -> Repository| {
        let queue = "type Queue\nend";
        more(repository(&[relay, ("queue", queue)])).graph()
    };
    // What a macro is given stands in the file as words that no reference covers.
    fn calling(all: Repository, given: &str) -> Repository {
        let text = format!("make!({given})");
        all.file("src/ways.rs", "src::ways", &text, |file| {
            let make = Target::Path(imported(tree("src::macros"), "make"));
            file.refer(ReferenceRole::Macro, &text, "make", make);
            file.word(given);
        })
    }
    fn calling_inside(all: Repository) -> Repository {
        let text = "fn all() { make!(Queue) }";
        all.file("src/ways.rs", "src::ways", text, |file| {
            let make = Target::Path(imported(tree("src::macros"), "make"));
            file.declare(DeclarationKind::Function, text, "all");
            file.refer(ReferenceRole::Macro, text, "make", make);
            file.word("Queue");
        })
    }
    // The file calls the type by a name of its own.
    fn calling_by_an_alias(all: Repository, of: &str) -> Repository {
        let text = "use Q; make!(Q)";
        all.file("src/ways.rs", "src::ways", text, |file| {
            file.import("use Q", Some("Q"), imported(tree("src::queue"), of));
            let make = Target::Path(imported(tree("src::macros"), "make"));
            file.refer(ReferenceRole::Macro, "make!(Q)", "make", make);
            file.word("Q");
        })
    }
    fn calling_by_a_type_alias(all: Repository, of: &str) -> Repository {
        let text = format!("type Q = {of}; make!(Q)");
        all.file("src/ways.rs", "src::ways", &text, |file| {
            let own = file.declare(DeclarationKind::Alias, &format!("type Q = {of};"), "Q");
            own.result = named(imported(tree("src::queue"), of));
            let of_it = Target::Path(imported(tree("src::queue"), of));
            file.refer(ReferenceRole::Type, &format!("= {of};"), of, of_it);
            let make = Target::Path(imported(tree("src::macros"), "make"));
            file.refer(ReferenceRole::Macro, "make!(Q)", "make", make);
            file.word("Q");
        })
    }
    // It has the name from a file that is as it was.
    fn with_names(all: Repository) -> Repository {
        let text = "type Q = Queue;";
        all.file("src/names.rs", "src::names", text, |file| {
            let own = file.declare(DeclarationKind::Alias, text, "Q");
            own.result = named(imported(tree("src::queue"), "Queue"));
            let queue = Target::Path(imported(tree("src::queue"), "Queue"));
            file.refer(ReferenceRole::Type, "= Queue;", "Queue", queue);
        })
    }
    // That file calls the type by a name of its own, which no other one sees.
    fn with_names_by_an_alias(all: Repository) -> Repository {
        let text = "use Queue as K; type Q = K;";
        all.file("src/names.rs", "src::names", text, |file| {
            let queue = || imported(tree("src::queue"), "Queue");
            file.import("use Queue as K;", Some("K"), queue());
            let own = file.declare(DeclarationKind::Alias, "type Q = K;", "Q");
            own.result = named(queue());
            file.refer(ReferenceRole::Type, "= K;", "K", Target::Path(queue()));
        })
    }
    // A block says by this name what a contract asks of the type.
    fn with_names_in_a_block(all: Repository) -> Repository {
        let text = "impl Shop { type Q = Queue; }";
        all.file("src/names.rs", "src::names", text, |file| {
            let queue = || imported(tree("src::queue"), "Queue");
            let shop = imported(tree("src::shop"), "Shop");
            file.declare(DeclarationKind::Implementation, text, "Shop")
                .target = Some(shop);
            let own = file.declare(DeclarationKind::Alias, "type Q = Queue;", "Q");
            own.result = named(queue());
            file.refer(
                ReferenceRole::Type,
                "= Queue;",
                "Queue",
                Target::Path(queue()),
            );
        })
    }
    let told = [
        (before(|all| all), after(|all| calling(all, "Queue"))),
        (before(|all| all), after(|all| calling(all, "run"))),
        (
            before(|all| all),
            after(|all| calling_by_an_alias(all, "Queue")),
        ),
        (
            before(|all| all),
            after(|all| calling_by_an_alias(all, "Other")),
        ),
        (
            before(|all| all),
            after(|all| calling_by_a_type_alias(all, "Queue")),
        ),
        (
            before(|all| all),
            after(|all| calling_by_a_type_alias(all, "Other")),
        ),
        (
            before(with_names),
            after(|all| calling(with_names(all), "Q")),
        ),
        (
            before(with_names_by_an_alias),
            after(|all| calling(with_names_by_an_alias(all), "Q")),
        ),
        (
            before(with_names_in_a_block),
            after(|all| calling(with_names_in_a_block(all), "Q")),
        ),
        (before(|all| all), after(|all| calling(all, "Other"))),
        // Inside a function it stands for what that function does.
        (before(|all| all), after(calling_inside)),
        // It is as it was, and so is what it declares.
        (
            before(|all| calling(all, "Queue")),
            after(|all| calling(all, "Queue")),
        ),
    ]
    .map(|(before, after)| {
        let answer = reached(&before, &after, wide());
        let the_macro = (GapReason::MacroCall, Some(path("src/ways.rs")));
        let is_said = doubts(&answer).contains(&the_macro);
        let mut used = consumers(&answer.result);
        used.retain(|one| one.ends_with("Queue::run"));
        (used, is_said)
    });
    let used = "before 1 relay#relay calls queue#Queue::run".to_owned();
    let open = (vec![used.clone()], true);
    let broken = (vec![format!("broken {used}")], false);
    assert_eq!(
        told,
        [
            open.clone(),
            open.clone(),
            open.clone(),
            broken.clone(),
            open.clone(),
            broken.clone(),
            open.clone(),
            open,
            broken.clone(),
            broken.clone(),
            broken.clone(),
            broken
        ]
    );
}

#[test]
fn a_use_is_not_broken_where_a_macro_that_is_called_as_before_stands_for_something_else_now() {
    /// The words in the text of a macro.
    type Text = &'static str;

    // `make` is called outside every function, and what it writes there is said by its definition. That
    // may call another macro in turn.
    let state = |queue: &str, given: &str, (make, inner, other): (Text, Text, Text)| {
        let defined = |name: &'static str, word: Text| {
            move |file: &mut FactsBuilder| {
                let own = file.declare(DeclarationKind::Function, name, name);
                own.result = Term::unknown(GapReason::MacroCall, None);
                own.body = Digest::of(word.as_bytes());
                file.word(word);
            }
        };
        let text = format!("make!({given})");
        repository(&[("relay", "fn relay { queue::Queue.run }"), ("queue", queue)])
            .file("src/make.rs", "src::make", "make", defined("make", make))
            .file(
                "src/inner.rs",
                "src::inner",
                "inner",
                defined("inner", inner),
            )
            .file(
                "src/other.rs",
                "src::other",
                "other",
                defined("other", other),
            )
            .file("src/ways.rs", "src::ways", &text, |file| {
                let make = Target::Path(imported(tree("src::make"), "make"));
                file.refer(ReferenceRole::Macro, &text, "make", make);
                file.word(given);
            })
            .graph()
    };
    let as_it_was = ("inner", "stay", "stay");
    let told = [
        ("Queue", ("run", "stay", "stay")),
        ("Queue", ("inner", "run", "stay")),
        // Nobody calls the one that changed.
        ("Queue", ("inner", "stay", "run")),
        // It is given another type.
        ("Other", ("run", "stay", "stay")),
    ]
    .map(|(given, now)| {
        let before = state("type Queue\n  fn run\nend", given, as_it_was);
        let after = state("type Queue\nend", given, now);
        let answer = reached(&before, &after, wide());
        let the_call = (GapReason::MacroCall, Some(path("src/ways.rs")));
        let mut used = consumers(&answer.result);
        used.retain(|one| one.ends_with("Queue::run"));
        let is_broken = used.iter().any(|one| one.starts_with("broken"));
        (used, is_broken || doubts(&answer).contains(&the_call))
    });
    let used = "before 1 relay#relay calls queue#Queue::run".to_owned();
    let open = (vec![used.clone()], true);
    let broken = (vec![format!("broken {used}")], true);
    assert_eq!(told, [open.clone(), open, broken.clone(), broken]);
}

#[test]
fn a_use_is_not_broken_where_a_file_that_changed_may_give_the_type_its_member_from_outside() {
    type Beside = fn(Repository) -> Repository;

    /// A file that names the type, and has the name of the member where no reference covers it.
    fn giving(all: Repository) -> Repository {
        all.file("ways.ts", "ways", "Queue run", |file| {
            let queue = Target::Path(imported(tree("queue"), "Queue"));
            file.refer(ReferenceRole::Value, "Queue", "Queue", queue);
            file.word("run");
        })
    }
    /// One that names the type, and by its path something of its own that is called like the member.
    fn naming_its_own(all: Repository, role: ReferenceRole) -> Repository {
        all.file("ways.ts", "ways", "Queue { run }", |file| {
            let queue = Target::Path(imported(tree("queue"), "Queue"));
            file.refer(ReferenceRole::Value, "Queue", "Queue", queue);
            let own = leads_to(tree("ways"), "run", NameGround::SameFile);
            file.refer(role, "{ run }", "run", Target::Path(own));
        })
    }
    /// One that declares a type with the member.
    fn declaring(all: Repository, name: &str) -> Repository {
        let text = format!("type {name} {{ run }}");
        all.file("ways.ts", "ways", &text, |file| {
            file.declare(DeclarationKind::Interface, &text, name);
            file.declare(DeclarationKind::Method, "run", "run");
        })
    }
    let nothing: Beside = |all| all;
    let rows: [(&str, Beside, Beside, bool); 8] = [
        ("a new file with the names of both", nothing, giving, false),
        ("one that is as it was", giving, giving, true),
        (
            "one that writes the member as the short form of a value of its own",
            nothing,
            |all| naming_its_own(all, ReferenceRole::Value),
            false,
        ),
        (
            "one that calls a function of its own with the name",
            nothing,
            |all| naming_its_own(all, ReferenceRole::Call),
            true,
        ),
        (
            "one that does not name the type",
            nothing,
            |all| all.file("ways.ts", "ways", "run", |file| file.word("run")),
            true,
        ),
        (
            "one that only uses the member",
            nothing,
            |all| {
                all.file("ways.ts", "ways", "own: Queue; own.run()", |file| {
                    let queue = imported(tree("queue"), "Queue");
                    let own = Target::Path(queue.clone());
                    file.refer(ReferenceRole::Type, "own: Queue", "Queue", own);
                    let run = member(named(queue), "run");
                    file.refer(ReferenceRole::Call, "own.run()", "run", run);
                })
            },
            true,
        ),
        (
            "one that declares a type of the name with the member",
            nothing,
            |all| declaring(all, "Queue"),
            false,
        ),
        (
            "one that declares another type with the member",
            nothing,
            |all| declaring(all, "Other"),
            true,
        ),
    ];
    let told = rows.map(|(what, before, after, _)| {
        let state = |queue: &str, beside: Beside| {
            let all = Repository::default()
                .file("queue.ts", "queue", queue, |file| {
                    file.declare(DeclarationKind::Type, queue, "Queue");
                    if queue.contains("run") {
                        file.declare(DeclarationKind::Method, "run", "run");
                    }
                })
                .file("use.ts", "use", "go() { run() }", |file| {
                    let run = member(named(imported(tree("queue"), "Queue")), "run");
                    caller(file, "go() { run() }", "go", "run", run);
                });
            beside(all).graph()
        };
        let before = state("Queue { run }", before);
        let after = state("Queue { }", after);
        let answer = reached(&before, &after, wide());
        let mut used = consumers(&answer.result);
        used.retain(|one| one.ends_with("Queue::run"));
        let said = doubts(&answer);
        let said = said.contains(&(GapReason::DynamicRegistration, Some(path("ways.ts"))));
        (what, used, said)
    });
    let expected = rows.map(|(what, _, _, is_broken)| {
        let broken = if is_broken { "broken " } else { "" };
        let used = format!("{broken}before 1 use.ts#go calls queue.ts#Queue::run");
        (what, vec![used], !is_broken)
    });
    assert_eq!(told, expected);
}

#[test]
fn a_use_is_broken_unless_the_file_that_it_is_led_to_now_was_not_read() {
    let relay = ("relay", "fn relay { queue::start }");
    let told = |files: &[(&str, &str)], unread: &str| {
        // It has the text that it had, so that only the way of the name leads to it.
        let before = without(program(&[relay, ("queue", "fn start")]), unread);
        let after = without(program(files), unread);
        let answer = reached_with_texts_compared(&before, &after);
        let is_said = doubts(&answer).contains(&(GapReason::FileTooLarge, Some(path(unread))));
        let mut used = consumers(&answer.result);
        used.retain(|one| one.ends_with("relay#relay calls queue#start"));
        (used, is_said)
    };
    let to_deep = [("relay", "fn relay { deep::start }"), ("queue", "")];
    let used = "before 1 relay#relay calls queue#start".to_owned();
    let open = (vec![used.clone()], true);
    let broken = (vec![format!("broken {used}")], false);
    assert_eq!(
        [
            told(&to_deep, "src/deep.rs"),
            told(
                &[relay, ("queue", "pass start = deep::start")],
                "src/deep.rs"
            ),
            told(&[relay, ("queue", "pass * = deep")], "src/deep.rs"),
            // Nothing leads to this one, and it is as it was.
            told(&to_deep, "src/other.rs"),
            // The name leads to its place, where no loader looks for code in such a format.
            told(&[relay, ("queue", "")], "src/queue.sql"),
        ],
        [open.clone(), open.clone(), open, broken.clone(), broken,]
    );
}

#[test]
fn a_definition_of_a_file_that_one_state_did_not_read_is_neither_surely_gone_nor_surely_new() {
    let relay = ("relay", "fn relay { queue::start }");
    let at = path("src/queue.rs");
    let read = program(&[relay, ("queue", "fn start")]);
    let unread = |files: &[(&str, &str)], reason| {
        let gap = Gap {
            path: Some(at.clone()),
            ..Gap::new(reason)
        };
        with_reader(program(files), |reader| reader.with_gaps(vec![gap]))
    };
    for (unread, reason) in [
        // The state does not list a file that is too large.
        (
            unread(&[relay], GapReason::FileTooLarge),
            GapReason::FileTooLarge,
        ),
        (
            unread(&[relay, ("queue", "")], GapReason::GrammarError),
            GapReason::GrammarError,
        ),
    ] {
        let told = [(&read, &unread), (&unread, &read)].map(|(before, after)| {
            let answer = reached(before, after, wide());
            let is_said = doubts(&answer).contains(&(reason, Some(at.clone())));
            (changes(&answer.result), consumers(&answer.result), is_said)
        });
        let one = |change: &str, side: &str| {
            (
                vec![change.to_owned()],
                vec![format!("{side} 1 relay#relay calls queue#start")],
                true,
            )
        };
        let expected = [
            one(
                "removed queue#start; it is not known whether the file still has it",
                "before",
            ),
            one(
                "added queue#start; it is not known whether the file had it before",
                "after",
            ),
        ];
        assert_eq!(told, expected, "{reason:?}");
    }
}

#[test]
fn a_part_whose_time_ends_before_the_states_are_compared_can_be_asked_for_again() {
    let state = |body: &str| {
        let text = format!("fn root {{ {body} }}\nfn one {{ root }}\nfn two {{ root }}");
        program(&[("a", &text)])
    };
    let (before, after) = (state("1"), state("2"));
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let ask = |budget: &dyn Budget, more: Option<&Continuation>| {
        let old = Engine::new(&before.reader, budget);
        impact(&old, &after.engine(), &delta, &limits(8, 1), more).unwrap()
    };
    let first = ask(&Endless, None);
    assert!(first.more.is_some());
    let early = ask(&Ends(Cell::new(0)), first.more.as_ref());
    assert_eq!(early.stopped(), Some(StopReason::Time));
    assert_eq!(early.more, first.more);
}
