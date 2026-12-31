//! When a name that comes in with everything of a module is proven.

use yw_code_model::facts::{
    Candidate, Condition, DeclarationKind, ModuleRef, NameGround, ReferenceRole, Target, Visibility,
};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;

use super::support::{
    Repository, Told, a_dependency, a_package, a_root, absolute, caller, candidate, imported,
    namespace, one_of, told, tree,
};

const SEND: &str = "fn send() {}";
const PROVEN: &[&str] = &["proven src/a.rs#send()"];
const POSSIBLE: &[&str] = &["possible src/a.rs#send()"];

fn sender(visibility: Visibility) -> impl FnOnce(&mut FactsBuilder) {
    move |file| {
        file.declare(DeclarationKind::Function, SEND, "send")
            .visibility = visibility;
    }
}

/// Two modules that hold `send`, the first one as its own.
fn two(visibility: Visibility) -> Repository {
    Repository::default()
        .file("src/a.rs", "src::a", SEND, sender(visibility))
        .file("src/b.rs", "src::b", SEND, sender(Visibility::Public))
}

/// What is told of a call of `send` in a module that takes in everything of others.
fn asked_from(repository: Repository, module: &str, all: &[&str], path: Vec<Candidate>) -> Told {
    let globs: Vec<String> = all.iter().map(|of| format!("use {of};")).collect();
    let text = format!("{} fn ask() {{ send() }}", globs.join(" "));
    repository
        .file("src/ask.rs", module, &text, |file| {
            for (piece, of) in globs.iter().zip(all) {
                file.import(piece, None, imported(tree(of), "*")).everything = true;
            }
            let own = "fn ask() { send() }";
            caller(file, own, "ask", "send", Target::Path(one_of(path)));
        })
        .graph()
        .told("src/ask.rs", "fn ask() { send() }", "send")
}

fn glob(module: &str) -> Candidate {
    candidate(tree(module), "send", NameGround::Glob, 0)
}

#[test]
fn a_glob_gives_what_is_private_only_to_the_modules_below() {
    let later = || candidate(tree("src::b"), "send", NameGround::SameModule, 1);
    let b = &["proven src/b.rs#send()"][..];
    let unsure = told(POSSIBLE, &[GapReason::NotStated]);
    for (visibility, from, expected) in [
        (Visibility::Private, "src::a::tests", told(PROVEN, &[])),
        (Visibility::Private, "src::other", told(b, &[])),
        (Visibility::Public, "src::other", told(PROVEN, &[])),
        // How much of the package sees it is not stated, and its nearest part surely does.
        (Visibility::Package, "src::other", told(PROVEN, &[])),
        (Visibility::Package, "lib::other", unsure),
    ] {
        let path = vec![glob("src::a"), later()];
        let told = asked_from(two(visibility), from, &["src::a"], path);
        assert_eq!(told, expected, "{visibility:?} from {from}");
    }
}

#[test]
fn what_a_module_keeps_to_itself_is_not_what_it_offers_in_a_language_without_nested_modules() {
    let index = "function send() {} export * from './b';";
    let ask = "function ask() { send(); }";
    let graph = Repository::default()
        .file("src/b.ts", "src::b", SEND, sender(Visibility::Public))
        .file("src/index.ts", "src", index, |file| {
            file.declare(DeclarationKind::Function, "function send() {}", "send")
                .visibility = Visibility::Private;
            let all = file.import("export * from './b';", None, imported(tree("src::b"), "*"));
            all.everything = true;
            all.exported = true;
        })
        .file("src/ask.ts", "src::ask", ask, |file| {
            let send = Target::Path(imported(tree("src"), "send"));
            caller(file, ask, "ask", "send", send);
        })
        .graph();
    assert_eq!(
        graph.told("src/ask.ts", ask, "send"),
        told(&["proven src/b.ts#send()"], &[])
    );
}

#[test]
fn what_a_module_has_itself_stands_before_what_it_offers_with_everything_of_another_one() {
    // The module below sees both, and in this language a name stands before every glob.
    for (declares, expected) in [
        (true, "proven src/up.rs#send()"),
        (false, "proven src/a.rs#send()"),
    ] {
        let text = "pub use b; fn send() {} use a;";
        let above = two(Visibility::Public).file("src/up.rs", "src::up", text, |file| {
            let all = file.import("pub use b;", None, imported(tree("src::b"), "*"));
            all.everything = true;
            all.exported = true;
            if declares {
                sender(Visibility::Private)(file);
            } else {
                file.import("use a;", Some("send"), imported(tree("src::a"), "send"));
            }
        });
        let path = vec![candidate(tree("src::up"), "send", NameGround::Import, 0)];
        let told_below = asked_from(above, "src::up::ask", &[], path);
        assert_eq!(told_below, told(&[expected], &[]));
    }
}

/// The beginning of a function whose line binds a name of the module.
const SWAP: &str = "def swap(): ";

/// What is told of `send` of a Python module of these lines, asked for by its name or with
/// everything of the module. `a` and `b` have the name, `lacks` does not, and `gone` is not here. A
/// line may stand under an `if` or in a function that gives the module its name, and `send = other`
/// gives the name of the definition another value.
fn of_python(lines: &[&str], ground: NameGround) -> Told {
    let ask = "fn ask() { send() }";
    let is_listed = lines.iter().any(|line| line.starts_with("__all__"));
    Repository::default()
        .file("a.py", "a", SEND, sender(Visibility::Public))
        .file("b.py", "b", SEND, sender(Visibility::Public))
        .file("lacks.py", "lacks", "", |_| {})
        .file("late.py", "late", &lines.join("\n"), |file| {
            let conditions = |on: Option<&str>| on.into_iter().map(Condition::of).collect();
            for line in lines {
                let under = line.strip_prefix("if ");
                let under = under.and_then(|line| line.split_once(": "));
                let (condition, line) = under.map_or((None, *line), |(on, line)| (Some(on), line));
                let (condition, line) = if let Some(held) = line.strip_prefix(SWAP) {
                    file.declare(DeclarationKind::Function, line, "swap");
                    (Some("def swap"), held)
                } else {
                    (condition, line)
                };
                let import = line.strip_prefix("from ");
                match import.and_then(|line| line.split_once(" import ")) {
                    Some((of, "*")) => {
                        let all = file.import(line, None, imported(tree(""), of));
                        all.everything = true;
                        // A list of names that the file all has itself takes none of a star.
                        all.exported = !is_listed;
                        all.conditions = conditions(condition);
                    }
                    Some((of, name)) => {
                        let one = file.import(line, Some(name), imported(tree(of), name));
                        one.exported = true;
                        one.conditions = conditions(condition);
                    }
                    None if line.starts_with("def ") => {
                        let own = file.declare(DeclarationKind::Function, line, "send");
                        own.conditions = conditions(condition);
                        own.rebound = lines.contains(&"send = other");
                    }
                    None => {}
                }
            }
        })
        .file("ask.py", "ask", ask, |file| {
            let path = one_of(vec![candidate(tree("late"), "send", ground, 0)]);
            caller(file, ask, "ask", "send", Target::Path(path));
        })
        .graph()
        .told("ask.py", ask, "send")
}

#[test]
fn everything_that_a_python_module_takes_in_replaces_the_names_it_had_before() {
    use NameGround::{Glob, Import};
    const DEF: &str = "def send(): pass";
    const ALL: &str = "__all__ = ['send']";
    const ALL_OF_A: &str = "from a import *";
    const FALLBACK: &str = "if slow: def send(): pass";
    let a = || told(&["proven a.py#send()"], &[]);
    let own = || told(&["proven late.py#send()"], &[]);
    let unsure = told(&["possible late.py#send()"], &[GapReason::UnresolvedName]);
    let a_or = |other: &str| {
        told(
            &["possible a.py#send()", &format!("possible {other}#send()")],
            &[GapReason::Conditional, GapReason::SeveralTargets],
        )
    };
    let b = told(&["proven b.py#send()"], &[]);
    let anew = told(&["possible a.py#send()"], &[GapReason::DynamicRegistration]);
    for (lines, ground, expected) in [
        (&[DEF, ALL_OF_A][..], Import, a()),
        (&[ALL_OF_A, DEF], Import, own()),
        (&[DEF, "from lacks import *"], Import, own()),
        (&[DEF, "from gone import *"], Import, unsure),
        (&["from b import send", ALL_OF_A], Import, a()),
        (&["from b import *", ALL_OF_A], Import, a()),
        // The list says which names others get, and not whose they are.
        (&[ALL, DEF, ALL_OF_A], Import, a()),
        (&[ALL, DEF, ALL_OF_A], Glob, a()),
        // What is taken in under a condition only may leave the name as it was.
        (&[DEF, "if fast: from a import *"], Import, a_or("late.py")),
        (
            &["if fast: from a import *", "if slow: from b import *"],
            Import,
            told(
                &["possible a.py#send()", "possible b.py#send()"],
                &[GapReason::Conditional],
            ),
        ),
        // Nor does what the module binds under a condition only replace what was taken in before.
        (&[ALL_OF_A, FALLBACK], Import, a_or("late.py")),
        (
            &[ALL_OF_A, "if slow: from b import send"],
            Import,
            a_or("b.py"),
        ),
        (&[ALL, ALL_OF_A, FALLBACK], Glob, a_or("late.py")),
        (&[ALL_OF_A, FALLBACK, "from b import *"], Import, b),
        // A function may run behind everything that the module takes in.
        (
            &["def swap(): from b import send", ALL_OF_A],
            Import,
            a_or("b.py"),
        ),
        // Where the value is given is not stated, and it may be behind what is taken in.
        (&[DEF, ALL_OF_A, "send = other"], Import, anew),
    ] {
        assert_eq!(of_python(lines, ground), expected, "{lines:?} {ground:?}");
    }
}

#[test]
fn a_star_whose_module_has_a_name_only_sometimes_leaves_what_the_file_bound_before_it() {
    let late = "from fast import *\ndef setup(): global push; push = other";
    let own = "def push(): pass";
    let ask = "def ask(): push()";
    let asked = |is_bound: bool| {
        let bound = if is_bound { own } else { "" };
        let text = format!("{bound}\nfrom late import *\n{ask}");
        let mut path = vec![candidate(tree("late"), "push", NameGround::Glob, 0)];
        if is_bound {
            path.push(candidate(tree("ask"), "push", NameGround::SameFile, 1));
        }
        Repository::default()
            .file("fast.py", "fast", "", |_| {})
            .file("spare.py", "spare", "def other(): pass", |file| {
                file.declare(DeclarationKind::Function, "def other(): pass", "other");
            })
            .file("late.py", "late", late, |file| {
                let fast = file.import("from fast import *", None, imported(tree("fast"), "*"));
                fast.everything = true;
                fast.exported = true;
                let other = imported(tree("spare"), "other");
                let push = file.import("push = other", Some("push"), other);
                push.exported = true;
                push.conditions = vec![Condition::of("def setup")];
            })
            .file("ask.py", "ask", &text, |file| {
                if is_bound {
                    file.declare(DeclarationKind::Function, own, "push");
                }
                let all = imported(tree("late"), "*");
                file.import("from late import *", None, all).everything = true;
                caller(file, ask, "ask", "push", Target::Path(one_of(path)));
            })
            .graph()
            .told("ask.py", ask, "push")
    };
    assert_eq!(
        [true, false].map(asked),
        [
            told(
                &["possible ask.py#push()", "possible spare.py#other()"],
                &[GapReason::Conditional, GapReason::SeveralTargets],
            ),
            told(&["possible spare.py#other()"], &[GapReason::Conditional]),
        ]
    );
}

#[test]
fn everything_of_a_module_of_javascript_is_without_its_default() {
    let text = "fn default() {}";
    let ask = "fn ask() { it() }";
    let nothing = || told(&[], &[GapReason::UnresolvedName]);
    for (extension, expected) in [
        ("ts", nothing()),
        ("js", nothing()),
        // Elsewhere it is a name like any other.
        ("rs", told(&["proven src/a.rs#default()"], &[])),
    ] {
        let at = |name: &str| format!("src/{name}.{extension}");
        let told_there = Repository::default()
            .file(&at("a"), "src::a", text, |file| {
                file.declare(DeclarationKind::Function, text, "default");
            })
            .file(&at("all"), "src::all", "all of a", |file| {
                let all = file.import("all of a", None, imported(tree("src::a"), "*"));
                all.everything = true;
                all.exported = true;
            })
            .file(&at("ask"), "src::ask", ask, |file| {
                let default = Target::Path(imported(tree("src::all"), "default"));
                caller(file, ask, "ask", "it", default);
            })
            .graph()
            .told(&at("ask"), ask, "it");
        assert_eq!(told_there, expected, "{extension}");
    }
}

/// What is told of `post::send()` where everything of the module above comes in, and where a
/// module `post` of the source root is meant when that one has none.
fn through_a_path(above: Repository, all: &str) -> Told {
    let text = "use super; fn ask() { post::send() }";
    above
        .package({
            let mut own = a_package("own", Ecosystem::cargo(), "");
            own.roots = vec![a_root("src", "")];
            own
        })
        .file("src/post.rs", "src::post", SEND, sender(Visibility::Public))
        .file("src/up/tests.rs", "src::up::tests", text, |file| {
            file.import("use super;", None, imported(tree(all), "*"))
                .everything = true;
            let path = one_of(vec![
                candidate(tree(&format!("{all}::post")), "send", NameGround::Glob, 0),
                candidate(absolute("post"), "send", NameGround::Import, 1),
            ]);
            caller(
                file,
                "fn ask() { post::send() }",
                "ask",
                "send",
                Target::Path(path),
            );
        })
        .graph()
        .told("src/up/tests.rs", "fn ask() { post::send() }", "send")
}

#[test]
fn a_module_that_a_glob_surely_does_not_bring_in_leaves_no_doubt() {
    let there = || Repository::default().file("src/up.rs", "src::up", "", |_| {});
    let post = "src/post.rs#send()";
    assert_eq!(
        through_a_path(there(), "src::up"),
        told(&[&format!("proven {post}")], &[])
    );
    // Of a module that is not here it is not known what it brings in.
    assert_eq!(
        through_a_path(there(), "src::gone"),
        told(&[&format!("possible {post}")], &[GapReason::UnresolvedName])
    );
    let own_post = "mod post { fn send() {} }";
    let holds_one = Repository::default().file("src/up.rs", "src::up", own_post, |file| {
        file.declare(DeclarationKind::Module, own_post, "post");
        file.declare(DeclarationKind::Function, SEND, "send").module = vec!["post".to_owned()];
    });
    assert_eq!(
        through_a_path(holds_one, "src::up"),
        told(&["proven src/up.rs#post::send()"], &[])
    );
}

#[test]
fn what_the_language_brings_into_every_file_is_proven_where_nothing_nearer_has_the_name() {
    let ask = "function ask() { send(); }";
    let told_with = |far: &[&str]| {
        let mut own = a_package("own", Ecosystem::composer(), "");
        own.roots = vec![a_root("src", "Acme")];
        own.dependencies = vec![a_dependency("far", far)];
        Repository::default()
            .package(own)
            .file("src/all.php", "", "function send() {}", |file| {
                file.declare(DeclarationKind::Function, "function send() {}", "send");
            })
            .file("src/ask.php", "Acme::Shop", ask, |file| {
                let path = one_of(vec![
                    candidate(namespace("Acme::Shop"), "send", NameGround::SameModule, 0),
                    candidate(namespace(""), "send", NameGround::Ambient, 1),
                ]);
                caller(file, ask, "ask", "send", Target::Path(path));
            })
            .graph()
            .told("src/ask.php", ask, "send")
    };
    let all = "src/all.php#send()";
    assert_eq!(told_with(&["Far"]), told(&[&format!("proven {all}")], &[]));
    // The package adds to the same namespace, and its code is not here.
    assert_eq!(
        told_with(&["Acme::Shop"]),
        told(&[&format!("possible {all}")], &[GapReason::ExternalPackage])
    );
}

#[test]
fn a_reading_of_an_import_that_no_module_can_be_leaves_the_others_their_say() {
    use NameGround::{Glob, Import};
    // Whether the module `order` says that it has one inside that another file holds, and whether
    // a macro may declare one in it.
    let order = |says_so: bool, expands: bool| {
        let text = "fn order() {} fn send() {} make!();";
        Repository::default().file("src/order.rs", "src::order", text, move |file| {
            for name in ["order", "send"] {
                let piece = format!("fn {name}() {{}}");
                file.declare(DeclarationKind::Function, &piece, name);
            }
            if says_so {
                file.child(tree("src::order::order"), Vec::new());
            }
            if expands {
                let far = Target::Path(imported(tree("src::macros"), "make"));
                file.refer(ReferenceRole::Macro, "make!()", "make", far);
            }
        })
    };
    let one = |module: ModuleRef, ground, rank| candidate(module, "send", ground, rank);
    let both = || {
        vec![
            one(tree("src::order"), Import, 0),
            one(tree("src::order::order"), Import, 0),
        ]
    };
    let far_first = || {
        vec![
            one(absolute("order"), Import, 0),
            one(tree("src::order"), Glob, 1),
        ]
    };
    let sure = || told(&["proven src/order.rs#send()"], &[]);
    let unsure = |reason| told(&["possible src/order.rs#send()"], &[reason]);
    let asked = |world, path| asked_from(world, "src::ask", &["src::order"], path);
    assert_eq!(asked(order(false, false), both()), sure());
    assert_eq!(
        asked(order(true, false), both()),
        unsure(GapReason::UnresolvedName)
    );
    assert_eq!(
        asked(order(false, true), both()),
        unsure(GapReason::MacroCall)
    );
    let inside_first = || {
        vec![
            one(tree("src::order::order"), Import, 0),
            one(tree("src::order"), Glob, 1),
        ]
    };
    assert_eq!(asked(order(false, false), inside_first()), sure());
    // Where a macro may declare the module, the import may mean that one alone.
    assert_eq!(
        asked(order(false, true), inside_first()),
        told(&[], &[GapReason::MacroCall])
    );
    // Without a manifest it is not known which packages there are.
    let own = a_package("own", Ecosystem::cargo(), "");
    let listed = order(false, false).package(own);
    assert_eq!(asked(listed, far_first()), sure());
    assert_eq!(
        asked(order(false, false), far_first()),
        told(&[], &[GapReason::UnresolvedName])
    );
}
