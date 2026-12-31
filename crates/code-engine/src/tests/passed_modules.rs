//! Modules that other modules pass on, and what is named through them.

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{
    DeclarationKind, ModuleRef, NameGround, NamePath, ReferenceRole, SupertypeRole, Target,
    Visibility,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;
use yw_code_model::terms::{Term, TermKind};

use super::support::{
    Graph, Repository, Told, a_dependency, a_package, a_root, absolute, caller, candidate,
    declared, directory, imported, member, named, one_of, path, root, stands_under, steps_of, told,
    tree, under,
};

const PUSH: &str = "fn push() {}";

fn pushes(file: &mut FactsBuilder) {
    file.declare(DeclarationKind::Function, PUSH, "push");
}

/// Passes something on under a name.
fn pass(file: &mut FactsBuilder, piece: &str, name: &str, path: NamePath) {
    file.import(piece, Some(name), path).exported = true;
}

/// Passes a whole module on under a name.
fn pass_whole(file: &mut FactsBuilder, piece: &str, name: &str, path: NamePath) {
    let import = file.import(piece, Some(name), path);
    import.exported = true;
    import.everything = true;
}

const API: &str = "use queue; use mail; use far; use up; use down; use on;";

/// A package whose module `api` passes on a module of its own, one of another package here and one
/// of a package that is not here.
fn world() -> Repository {
    let mut app = a_package("app", Ecosystem::cargo(), "app");
    app.roots = vec![a_root("app/src", "")];
    let mut mail = a_dependency("yw-mail", &["yw_mail"]);
    mail.local = Some(directory("mail"));
    app.dependencies = vec![mail, a_dependency("far", &["far"])];
    let mut mail = a_package("yw-mail", Ecosystem::cargo(), "mail");
    mail.roots = vec![a_root("mail/src", "")];
    let kinds = "enum Kind { Open } fn post() {}";
    Repository::default()
        .package(app)
        .package(mail)
        .file("mail/src/lib.rs", "mail::src", kinds, |file| {
            file.declare(DeclarationKind::Enum, "enum Kind { Open }", "Kind");
            file.declare(DeclarationKind::Variant, "Open", "Open");
            file.declare(DeclarationKind::Function, "fn post() {}", "post");
        })
        .file("mail/src/deep.rs", "mail::src::deep", PUSH, pushes)
        .file("app/src/lib.rs", "app::src", "", |_| {})
        .file("app/src/queue.rs", "app::src::queue", PUSH, pushes)
        .file("app/src/api.rs", "app::src::api", API, |file| {
            pass(file, "use queue;", "queue", imported(root(""), "queue"));
            pass(file, "use mail;", "mail", imported(absolute(""), "yw_mail"));
            pass(file, "use far;", "far", imported(absolute(""), "far"));
            pass(file, "use up;", "up", imported(root("circle"), "down"));
            pass(file, "use on;", "on", imported(root(""), "queue"));
        })
        .file("app/src/circle.rs", "app::src::circle", "use up;", |file| {
            pass(file, "use up;", "down", imported(root("api"), "up"));
        })
        .file("app/src/all.rs", "app::src::all", "use api;", |file| {
            let all = file.import("use api;", None, imported(root("api"), "*"));
            all.everything = true;
            all.exported = true;
        })
        .file("app/src/unix.rs", "app::src::unix", "use queue;", |file| {
            let queue = file.import("use queue;", Some("queue"), imported(root(""), "queue"));
            queue.exported = true;
            queue.conditions = under(&["unix"]);
        })
}

const ASK: &str = "fn ask() { it }";

fn asked(module: ModuleRef, name: &str) -> Graph {
    world()
        .file("app/src/ask.rs", "app::src::ask", ASK, |file| {
            file.declare(DeclarationKind::Function, ASK, "ask");
            let path = Target::Path(imported(module, name));
            file.refer(ReferenceRole::Value, "{ it }", "it", path);
        })
        .graph()
}

#[test]
fn a_name_behind_a_module_that_another_one_passes_on_leads_into_that_module() {
    let push = "app/src/queue.rs#push()";
    for (module, name, expected) in [
        (
            "api::queue",
            "push",
            told(&[&format!("proven {push}")], &[]),
        ),
        ("api::on", "push", told(&[&format!("proven {push}")], &[])),
        (
            "all::queue",
            "push",
            told(&[&format!("proven {push}")], &[]),
        ),
        (
            "unix::queue",
            "push",
            told(&[&format!("possible {push}")], &[GapReason::Conditional]),
        ),
        (
            "api::mail",
            "post",
            told(&["proven mail/src/lib.rs#post()"], &[]),
        ),
        (
            "api::mail::deep",
            "push",
            told(&["proven mail/src/deep.rs#push()"], &[]),
        ),
        // A type holds names as a module does.
        (
            "api::mail::Kind",
            "Open",
            told(&["proven mail/src/lib.rs#Kind::Open"], &[]),
        ),
        ("api", "queue", told(&[], &[])),
        (
            "api::queue",
            "gone",
            told(&[], &[GapReason::UnresolvedName]),
        ),
        ("api::gone", "push", told(&[], &[GapReason::UnresolvedName])),
        ("api::up", "push", told(&[], &[GapReason::UnresolvedName])),
        ("api::far", "push", told(&[], &[GapReason::ExternalPackage])),
    ] {
        let graph = asked(root(module), name);
        let told = graph.told("app/src/ask.rs", "{ it }", "it");
        assert_eq!(told, expected, "{module}::{name}");
    }
}

#[test]
fn everything_that_a_glob_takes_of_an_enumeration_are_its_values() {
    let kind = "enum Kind { Open fn open() {} }";
    let told_of = |name: &str| {
        Repository::default()
            .file("src/kind.rs", "src::kind", kind, |file| {
                file.declare(DeclarationKind::Enum, kind, "Kind");
                file.declare(DeclarationKind::Variant, "Open", "Open");
                file.declare(DeclarationKind::Method, "fn open() {}", "open");
            })
            .file("src/ask.rs", "src::ask", ASK, |file| {
                file.declare(DeclarationKind::Function, ASK, "ask");
                let glob = leads_to(tree("src::kind::Kind"), name, NameGround::Glob);
                file.refer(ReferenceRole::Value, "{ it }", "it", Target::Path(glob));
            })
            .graph()
            .told("src/ask.rs", "{ it }", "it")
    };
    assert_eq!(
        told_of("Open"),
        told(&["proven src/kind.rs#Kind::Open"], &[])
    );
    assert_eq!(told_of("open"), told(&[], &[GapReason::UnresolvedName]));
}

#[test]
fn the_steps_name_the_place_that_passed_the_module_on() {
    let graph = asked(root("api::queue"), "push");
    let steps = steps_of(&graph.resolution("app/src/ask.rs", "{ it }", "it"));
    let passed: Vec<_> = steps
        .iter()
        .filter(|step| step.what == StepKind::Reexport)
        .map(|step| (step.path.clone(), step.site.span.start))
        .collect();
    let at = graph.offset("app/src/api.rs", "use queue;", "use queue;");
    assert_eq!(passed, [(path("app/src/api.rs"), at)]);
}

/// Where a member leads that is taken of a module as a value, in `src/ask.ts`.
fn taken_of(repository: Repository, of: NamePath, name: &str) -> Told {
    let text = format!("function ask() {{ it.{name}(); }}");
    let taken = declared(TermKind::Class(Box::new(named(of))));
    repository
        .file("src/ask.ts", "src::ask", &text, |file| {
            caller(file, &text, "ask", name, member(taken, name));
        })
        .graph()
        .told("src/ask.ts", &text, name)
}

#[test]
fn a_module_that_is_a_value_has_what_it_offers_as_its_members() {
    let mail = "function push() {} function own() {} class Box { open() {} } const push2 = push;";
    let index = "export * as mail; import * as far; export { far }; export * as gone;";
    let world = || {
        Repository::default()
            .file("src/mail.ts", "src::mail", mail, |file| {
                use DeclarationKind::{Function, Method, Type};
                file.declare(Function, "function push() {}", "push");
                file.declare(Function, "function own() {}", "own")
                    .visibility = Visibility::Private;
                file.declare(Type, "class Box { open() {} }", "Box");
                file.declare(Method, "open() {}", "open");
            })
            .file("src/index.ts", "src", index, |file| {
                let mail = || imported(tree("src"), "mail");
                pass_whole(file, "export * as mail;", "mail", mail());
                let far = file.import("import * as far;", Some("near"), mail());
                far.everything = true;
                pass_whole(file, "export { far };", "far", mail());
                let gone = imported(tree("src"), "gone");
                pass_whole(file, "export * as gone;", "gone", gone);
            })
    };
    let push = || told(&["proven src/mail.ts#push()"], &[]);
    for (of, name, expected) in [
        ("mail", "push", push()),
        ("far", "push", push()),
        ("mail", "Box", told(&["proven src/mail.ts#Box"], &[])),
        ("mail", "nothing", told(&[], &[GapReason::UnresolvedName])),
        ("gone", "push", told(&[], &[GapReason::UnresolvedName])),
    ] {
        let of_it = imported(tree("src"), of);
        assert_eq!(taken_of(world(), of_it, name), expected, "{of}.{name}");
    }
}

fn value_of(path: NamePath) -> Term {
    declared(TermKind::ValueOf(path))
}

#[test]
fn a_python_module_that_takes_in_a_name_and_defines_it_too_may_give_either_to_who_imports_it() {
    let text = "try: from fast import push\nexcept ImportError: def push(): pass";
    let ask = "push()";
    let graph = Repository::default()
        .file("fast.py", "fast", PUSH, pushes)
        .file("late.py", "late", text, |file| {
            let fast = imported(tree("fast"), "push");
            pass(file, "from fast import push", "push", fast);
            file.declare(DeclarationKind::Function, "def push(): pass", "push");
        })
        .file("ask.py", "ask", ask, |file| {
            let push = Target::Path(imported(tree("late"), "push"));
            file.refer(ReferenceRole::Call, ask, "push", push);
        })
        .graph();
    let either = ["possible fast.py#push()", "possible late.py#push()"];
    assert_eq!(
        graph.told("ask.py", ask, "push"),
        told(&either, &[GapReason::SeveralTargets])
    );
}

#[test]
fn a_package_passes_on_the_module_inside_it_that_has_the_name_itself() {
    let text = "queue.push()";
    let graph = Repository::default()
        .file("acme/__init__.py", "acme", "from . import queue", |file| {
            let own = imported(tree("acme"), "queue");
            pass(file, "from . import queue", "queue", own);
        })
        .file("acme/queue.py", "acme::queue", "def push(): pass", |file| {
            file.declare(DeclarationKind::Function, "def push(): pass", "push");
        })
        .file("ask.py", "ask", text, |file| {
            let queue = value_of(imported(tree("acme"), "queue"));
            file.refer(ReferenceRole::Call, text, "push", member(queue, "push"));
        })
        .graph();
    assert_eq!(
        graph.told("ask.py", text, "push"),
        told(&["proven acme/queue.py#push()"], &[])
    );
}

#[test]
fn a_type_that_a_package_takes_out_of_a_module_of_the_same_name_is_found_behind_the_module() {
    let store = "class Store: def save(): pass";
    let text = "from acme import Store; class Kid(Store): pass; kid.save(); store.save(); push()";
    let graph = Repository::default()
        .file("acme/__init__.py", "acme", "from .Store import *", |file| {
            let all = imported(tree("acme"), "Store");
            let import = file.import("from .Store import *", None, all);
            import.everything = true;
            import.exported = true;
        })
        .file("acme/Store.py", "acme::Store", store, |file| {
            file.declare(DeclarationKind::Type, store, "Store");
            file.declare(DeclarationKind::Method, "def save(): pass", "save");
        })
        .file("shop/__init__.py", "shop", "from far import *", |file| {
            let import = file.import("from far import *", None, imported(absolute(""), "far"));
            import.everything = true;
            import.exported = true;
        })
        .file("shop/queue.py", "shop::queue", PUSH, pushes)
        .file("ask.py", "ask", text, |file| {
            let queue = value_of(imported(tree("shop"), "queue"));
            file.refer(ReferenceRole::Call, "push()", "push", member(queue, "push"));
            let taken = || imported(tree("acme"), "Store");
            for (role, piece) in [
                (ReferenceRole::Import, "import Store"),
                (ReferenceRole::Supertype, "Kid(Store)"),
            ] {
                file.refer(role, piece, "Store", Target::Path(taken()));
            }
            let kid = file.declare(DeclarationKind::Type, "class Kid(Store): pass;", "Kid");
            stands_under(kid, SupertypeRole::Extends, taken());
            let kid = leads_to(tree("ask"), "Kid", NameGround::SameFile);
            for (piece, of) in [("kid.save()", kid), ("store.save()", taken())] {
                file.refer(
                    ReferenceRole::Call,
                    piece,
                    "save",
                    member(named(of), "save"),
                );
            }
        })
        .graph();
    let told_of = ["kid.save()", "store.save()"].map(|piece| graph.told("ask.py", piece, "save"));
    let saved = || told(&["proven acme/Store.py#Store::save()"], &[]);
    assert_eq!(told_of, [saved(), saved()]);
    let used = ["import Store", "Kid(Store)"].map(|piece| graph.told("ask.py", piece, "Store"));
    let store = || told(&["proven acme/Store.py#Store"], &[]);
    assert_eq!(used, [store(), store()]);
    // Nobody knows whether the names of a package that is not here have that of a module.
    assert_eq!(
        graph.told("ask.py", "push()", "push"),
        told(&["proven shop/queue.py#push()"], &[])
    );
}

#[test]
fn a_name_that_a_package_takes_out_of_another_module_may_be_the_module_inside_it_too() {
    // Which of the two the package has depends on what was loaded last.
    let init = "from .core import *";
    let text = "import run; run(); run.helper()";
    let graph = Repository::default()
        .file("acme/__init__.py", "acme", init, |file| {
            let import = file.import(init, None, imported(tree("acme"), "core"));
            import.everything = true;
            import.exported = true;
        })
        .file("acme/core.py", "acme::core", "def run(): pass", |file| {
            file.declare(DeclarationKind::Function, "def run(): pass", "run");
        })
        .file("acme/run.py", "acme::run", "def helper(): pass", |file| {
            file.declare(DeclarationKind::Function, "def helper(): pass", "helper");
        })
        .file("ask.py", "ask", text, |file| {
            let run = || imported(tree("acme"), "run");
            for (role, piece) in [
                (ReferenceRole::Import, "import run"),
                (ReferenceRole::Call, "run()"),
            ] {
                file.refer(role, piece, "run", Target::Path(run()));
            }
            let helper = member(value_of(run()), "helper");
            file.refer(ReferenceRole::Call, "run.helper()", "helper", helper);
        })
        .graph();
    let told_of = [
        ("import run", "run"),
        ("run()", "run"),
        ("run.helper()", "helper"),
    ];
    assert_eq!(
        told_of.map(|(piece, name)| graph.told("ask.py", piece, name)),
        [
            told(
                &["possible acme/core.py#run()"],
                &[GapReason::SeveralTargets]
            ),
            // No module can be called.
            told(&["proven acme/core.py#run()"], &[]),
            told(
                &["possible acme/run.py#helper()"],
                &[GapReason::UnresolvedName, GapReason::SeveralTargets],
            ),
        ]
    );
}

#[test]
fn a_package_that_takes_a_name_from_a_module_which_passes_it_on_has_what_that_one_has_or_its_own_module()
 {
    // `acme` takes in everything of `core`, and that has the name from somewhere else.
    let state = |from: NamePath, inside: &str| {
        let init = "from .core import *";
        let deep = format!("{inside}/deep.py");
        Repository::default()
            .file("acme/__init__.py", "acme", init, |file| {
                let import = file.import(init, None, imported(tree("acme"), "core"));
                import.everything = true;
                import.exported = true;
            })
            .file("acme/core.py", "acme::core", "import run", |file| {
                pass(file, "import run", "run", from);
            })
            .file(
                "acme/run/__init__.py",
                "acme::run",
                "def go(): pass",
                |file| {
                    file.declare(DeclarationKind::Function, "def go(): pass", "go");
                },
            )
            .file(
                &deep,
                &deep.replace(".py", "").replace('/', "::"),
                "def run(): pass",
                |file| {
                    file.declare(DeclarationKind::Function, "def run(): pass", "run");
                },
            )
            .file("fast.py", "fast", "def go(): pass", |file| {
                file.declare(DeclarationKind::Function, "def go(): pass", "go");
            })
            .file("ask.py", "ask", "run(); run.go()", |file| {
                let run = || imported(tree("acme"), "run");
                file.refer(ReferenceRole::Import, "run", "run", Target::Path(run()));
                let go = member(value_of(run()), "go");
                file.refer(ReferenceRole::Call, "run.go()", "go", go);
            })
            .graph()
    };
    let deep = |inside: &str| {
        let from = imported(tree(&format!("{inside}/deep").replace('/', "::")), "run");
        state(from, inside).told("ask.py", "run", "run")
    };
    let whole = |from: NamePath| state(from, "acme/run").told("ask.py", "run.go()", "go");
    let own = "acme/run/__init__.py#go()";
    let (proven, possible) = (format!("proven {own}"), format!("possible {own}"));
    assert_eq!(
        [
            // Python loads a package before the modules inside it, so that what comes out of one of
            // these replaces the package.
            deep("acme/run"),
            deep("acme/other"),
            // The module itself, another one, and something that nobody knows.
            whole(imported(tree("acme"), "run")),
            whole(imported(tree(""), "fast")),
            whole(imported(absolute(""), "far")),
        ],
        [
            told(&["proven acme/run/deep.py#run()"], &[]),
            told(
                &["possible acme/other/deep.py#run()"],
                &[GapReason::SeveralTargets]
            ),
            told(&[&proven], &[]),
            told(
                &[&possible, "possible fast.py#go()"],
                &[GapReason::SeveralTargets]
            ),
            told(&[&possible], &[GapReason::UnresolvedName]),
        ]
    );
}

#[test]
fn an_import_of_a_whole_module_leads_to_it_and_not_to_what_has_its_name() {
    let api = "class Client { send() {} } const api = new Client();";
    let index = "export * as shared from './api'; export { api } from './api';";
    let app = "function ask() { shared.api.send(); }";
    let graph = Repository::default()
        .file("src/api.ts", "src::api", api, |file| {
            file.declare(
                DeclarationKind::Type,
                "class Client { send() {} }",
                "Client",
            );
            file.declare(DeclarationKind::Method, "send() {}", "send");
            let constant = "api = new Client()";
            file.declare(DeclarationKind::Constant, constant, "api")
                .result = named(imported(tree("src::api"), "Client"));
        })
        .file("src/index.ts", "src", index, |file| {
            let (whole, one) = (
                || imported(tree("src"), "api"),
                || imported(tree("src::api"), "api"),
            );
            pass_whole(file, "shared", "shared", whole());
            file.refer(
                ReferenceRole::Import,
                "shared",
                "shared",
                Target::Path(whole()),
            );
            pass(file, "{ api }", "api", one());
            file.refer(
                ReferenceRole::Import,
                "{ api }",
                "{ api }",
                Target::Path(one()),
            );
        })
        .file("src/app.ts", "src::app", app, |file| {
            let shared = || value_of(imported(tree("src"), "shared"));
            file.declare(DeclarationKind::Function, app, "ask");
            let taken = member(shared(), "api");
            file.refer(ReferenceRole::Field, "shared.api", "api", taken);
            let api = declared(TermKind::Member {
                receiver: Box::new(shared()),
                name: "api".to_owned(),
            });
            let sent = member(api, "send");
            file.refer(ReferenceRole::Call, "api.send", "send", sent);
        })
        .graph();
    let constant = || told(&["proven src/api.ts#api"], &[]);
    let index = |piece: &str| graph.told("src/index.ts", piece, piece);
    assert_eq!(index("shared"), told(&[], &[]));
    assert_eq!(index("{ api }"), constant());
    assert_eq!(graph.told("src/app.ts", "shared.api", "api"), constant());
    assert_eq!(
        graph.told("src/app.ts", "api.send", "send"),
        told(&["proven src/api.ts#Client::send()"], &[])
    );
}

#[test]
fn a_name_of_a_whole_module_is_the_module_wherever_the_file_uses_it() {
    let index = "export { api } from './api';";
    let app = "import * as held; import { api }; give(held); give(api); held.api; \
               import * as late; late.api;";
    let graph = Repository::default()
        .file("src/api.ts", "src::api", "const api = 1;", |file| {
            file.declare(DeclarationKind::Constant, "api = 1", "api");
        })
        .file("src/index.ts", "src", index, |file| {
            pass(file, "{ api }", "api", imported(tree("src::api"), "api"));
        })
        .file("src/app.ts", "src::app", app, |file| {
            // Both names are read from one place, and only the import says what is meant there.
            let place = |written: &str| NamePath {
                written: written.to_owned(),
                ..imported(tree("src"), "api")
            };
            file.import("* as held", Some("held"), place("held"))
                .everything = true;
            file.import("{ api }", Some("api"), place("api"));
            for (piece, name) in [("give(held)", "held"), ("give(api)", "api")] {
                file.refer(ReferenceRole::Value, piece, name, Target::Path(place(name)));
            }
            let mut late = place("late");
            late.candidates[0].conditions = under(&["debug"]);
            file.import("* as late", Some("late"), late.clone())
                .everything = true;
            for (piece, whole) in [("held.api", place("held")), ("late.api", late)] {
                let taken = member(value_of(whole), "api");
                file.refer(ReferenceRole::Field, piece, "api", taken);
            }
        })
        .graph();
    let constant = || told(&["proven src/api.ts#api"], &[]);
    let used = |piece: &str, name: &str| graph.told("src/app.ts", piece, name);
    assert_eq!(used("give(held)", "held"), told(&[], &[]));
    assert_eq!(used("give(api)", "api"), constant());
    assert_eq!(used("held.api", "api"), constant());
    assert_eq!(
        used("late.api", "api"),
        told(&["possible src/api.ts#api"], &[GapReason::Conditional])
    );
}

#[test]
fn a_type_is_no_module_that_an_import_takes_as_a_whole() {
    let app = "import * as kind; kind.open()";
    let graph = Repository::default()
        .file("src/shop.ts", "src::shop", "enum Kind {}", |file| {
            file.declare(DeclarationKind::Enum, "enum Kind {}", "Kind");
        })
        .file("src/app.ts", "src::app", app, |file| {
            // No file is here for what the import names.
            let gone = NamePath {
                written: "kind".to_owned(),
                ..imported(tree("src::shop"), "Kind")
            };
            file.import("* as kind", Some("kind"), gone.clone())
                .everything = true;
            let open = member(value_of(gone), "open");
            file.refer(ReferenceRole::Call, "kind.open()", "open", open);
        })
        .graph();
    assert_eq!(
        graph.told("src/app.ts", "kind.open()", "open"),
        told(&[], &[GapReason::UnresolvedName])
    );
}

#[test]
fn what_a_file_offers_is_offered_wherever_in_the_file_that_stands() {
    let own = |name: &str| leads_to(tree("lib::boxes"), name, NameGround::SameFile);
    let unknown = |written: &str| NamePath {
        candidates: Vec::new(),
        written: written.to_owned(),
    };
    let boxes = "keep() {} post() {} wrap = f() { own }; wrap = post; \
                 late = keep; change() { late = other }";
    let ask = "fn ask() { wrap() late() }";
    let told_in = |file: &str, asks: &str, called: &str| {
        Repository::default()
            .file(file, "lib::boxes", boxes, |file| {
                for (piece, name) in [
                    ("keep() {}", "keep"),
                    ("post() {}", "post"),
                    ("wrap = f() { own }", "wrap"),
                    ("change() { late = other }", "change"),
                ] {
                    file.declare(DeclarationKind::Function, piece, name)
                        .visibility = Visibility::Private;
                }
                // The first of them stands inside the declaration that it names.
                pass(file, "own", "wrap", own("wrap"));
                pass(file, "wrap = post", "wrap", own("post"));
                pass(file, "late = keep", "late", own("keep"));
                pass(file, "late = other", "late", unknown("other"));
            })
            .file(asks, "lib::ask", ask, |file| {
                let call = Target::Path(imported(tree("lib::boxes"), called));
                caller(file, ask, "ask", called, call);
            })
            .graph()
            .told(asks, ask, called)
    };
    let both = [
        "possible lib/boxes.js#post()",
        "possible lib/boxes.js#wrap()",
    ];
    assert_eq!(
        told_in("lib/boxes.js", "lib/ask.js", "wrap"),
        told(&both, &[GapReason::SeveralTargets])
    );
    assert_eq!(
        told_in("lib/boxes.js", "lib/ask.js", "late"),
        told(
            &["possible lib/boxes.js#keep()"],
            &[GapReason::UnresolvedName]
        )
    );
    // In Rust an item of a function is seen in the function only.
    assert_eq!(
        told_in("lib/boxes.rs", "lib/ask.rs", "late"),
        told(&["proven lib/boxes.rs#keep()"], &[])
    );
}

#[test]
fn a_module_in_two_languages_is_looked_through_for_each_that_asks() {
    let send = "export function send() {}";
    let all = "export * from './a'";
    let ask = "import { send } from './barrel'; send()";
    let asked = |order: [&str; 2]| {
        let text = order.map(|of| format!("export * from './{of}'")).join("; ");
        Repository::default()
            .file("src/a.ts", "src::a", "const none = 1", |_| {})
            .file("src/a.js", "src::a", send, |file| {
                file.declare(DeclarationKind::Function, send, "send");
            })
            .file("src/old.js", "src::old", all, |file| {
                let import = file.import(all, None, imported(tree("src::a"), "*"));
                import.everything = true;
                import.exported = true;
            })
            .file("src/barrel.ts", "src::barrel", &text, |file| {
                for of in order {
                    let piece = format!("export * from './{of}'");
                    let module = tree(&format!("src::{of}"));
                    let import = file.import(&piece, None, imported(module, "*"));
                    import.everything = true;
                    import.exported = true;
                }
            })
            .file("src/ask.ts", "src::ask", ask, |file| {
                let target = Target::Path(imported(tree("src::barrel"), "send"));
                file.refer(ReferenceRole::Call, "send()", "send", target);
            })
            .graph()
            .told("src/ask.ts", "send()", "send")
    };
    let expected = told(&["proven src/a.js#send()"], &[]);
    assert_eq!(asked(["old", "a"]), expected);
    assert_eq!(asked(["a", "old"]), expected);
}

#[test]
fn a_name_of_its_own_language_that_is_not_there_leaves_the_import_from_another_one() {
    let send = "export function send() {}";
    let own = |ground, rank| candidate(tree("src::a"), "send", ground, rank);
    let path = one_of(vec![
        own(NameGround::Ambient, 0),
        own(NameGround::Import, 1),
    ]);
    let asked = Repository::default()
        .file("src/a.js", "src::a", send, |file| {
            file.declare(DeclarationKind::Function, send, "send");
        })
        .file("src/ask.ts", "src::ask", "send()", |file| {
            file.refer(ReferenceRole::Call, "send()", "send", Target::Path(path));
        })
        .graph()
        .told("src/ask.ts", "send()", "send");
    assert_eq!(asked, told(&["proven src/a.js#send()"], &[]));
}
