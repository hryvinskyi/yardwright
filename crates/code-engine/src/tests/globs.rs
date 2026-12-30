//! When a name that comes in with everything of a module is proven.

use yw_code_model::facts::{
    Candidate, DeclarationKind, ModuleRef, NameGround, ReferenceRole, Target, Visibility,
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
