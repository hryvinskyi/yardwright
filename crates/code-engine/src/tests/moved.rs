//! What a build said of a revision, asked of the files that lie changed over it.

use yw_code_model::digest::Digest;
use yw_code_model::facts::{DeclarationKind, NameGround, ReferenceRole, Target};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;
use yw_code_model::packages::Package;
use yw_code_model::reader::Binding;

use super::support::{
    Endless, Graph, Repository, Told, a_dependency, a_package, a_root, build, build_outside,
    directory, far_send, imported, member, named, path, result_of, told, tree,
};
use crate::{Engine, OverBase, Unheld};

const MAIL: &str = "type Mail fn send() {} type Fax fn send(to) {}";
const RUN: &str = "fn run() { a().send() } fn odd() { made!().send() }";

/// The files whose state a case chooses, each with a signature and a body.
#[derive(Clone)]
struct State {
    /// What `a` gives, and its body.
    desk: (&'static str, &'static str),
    /// The signature of a function that states no result, and its body.
    kit: (&'static str, &'static str),
    /// The signatures of the functions of the other files.
    spare: &'static str,
    /// The body of what the build named.
    mail: &'static str,
    /// The body of what stands beside the calls.
    run: &'static str,
    /// Another file with the code of the calls.
    more: Option<&'static str>,
    script: &'static str,
    /// A module that the code of the calls imports.
    imports: Option<&'static str>,
    packages: Vec<Package>,
}

fn state() -> State {
    let package = |name: &str| {
        let mut package = a_package(name, Ecosystem::cargo(), name);
        package.roots = vec![a_root(&format!("{name}/src"), "")];
        package
    };
    let mut post = package("post");
    let mut kit = a_dependency("kit", &[]);
    kit.local = Some(directory("kit"));
    post.dependencies = vec![kit];
    State {
        desk: ("Mail", "1"),
        kit: ("1", "1"),
        spare: "1",
        mail: "1",
        run: "1",
        more: None,
        script: "1",
        imports: None,
        packages: vec![post, package("kit"), package("spare")],
    }
}

/// A file with one function.
fn one(name: &'static str, signature: &'static str) -> impl FnOnce(&mut FactsBuilder) {
    move |file| {
        let own = file.declare(DeclarationKind::Function, "fn", "fn");
        own.name = name.to_owned();
        own.signature = Digest::of(signature.as_bytes());
    }
}

fn mail(file: &mut FactsBuilder, body: &str) {
    for (holder, piece) in [
        ("Mail", "type Mail fn send() {}"),
        ("Fax", "type Fax fn send(to) {}"),
    ] {
        file.declare(DeclarationKind::Type, piece, holder);
        let send = &piece[piece.find("fn").unwrap()..];
        let send = file.declare(DeclarationKind::Method, send, "send");
        send.body = Digest::of(body.as_bytes());
    }
}

fn run(file: &mut FactsBuilder, state: &State) {
    let a = result_of(imported(tree("post::src::desk"), "a"));
    let calls = [
        ("fn run() { a().send() }", "run", member(a, "send")),
        ("fn odd() { made!().send() }", "odd", Target::Dynamic),
    ];
    for (piece, name, target) in calls {
        let own = file.declare(DeclarationKind::Function, piece, name);
        own.body = Digest::of(state.run.as_bytes());
        file.refer(ReferenceRole::Call, piece, "send", target);
    }
    if let Some(module) = state.imports {
        file.import(
            "run",
            None,
            leads_to(tree(module), "helped", NameGround::Import),
        );
    }
}

fn graph(state: &State) -> Graph {
    let mut repository = Repository::default()
        .file("post/src/mail.rs", "post::src::mail", MAIL, |file| {
            mail(file, state.mail);
        })
        .file("post/src/desk.rs", "post::src::desk", "fn a() {}", |file| {
            let a = file.declare(DeclarationKind::Function, "fn a() {}", "a");
            let (gives, body) = state.desk;
            a.result = named(imported(tree("post::src::mail"), gives));
            a.signature = Digest::of(gives.as_bytes());
            a.body = Digest::of(body.as_bytes());
        })
        .file("post/src/run.rs", "post::src::run", RUN, |file| {
            run(file, state)
        })
        .file("kit/src/lib.rs", "kit::src", "fn", |file| {
            one("helped", state.kit.0)(file);
            file.declare(DeclarationKind::Function, "fn", "fn").body =
                Digest::of(state.kit.1.as_bytes());
        })
        .file(
            "spare/src/lib.rs",
            "spare::src",
            "fn",
            one("spared", state.spare),
        )
        .file("script.rs", "script", "fn", one("script", state.script));
    if let Some(name) = state.more {
        repository = repository.file("post/src/more.rs", "post::src::more", "fn", one(name, "1"));
    }
    let packages = state.packages.iter().cloned();
    packages.fold(repository, Repository::package).graph()
}

const CALLS: [&str; 2] = ["fn run() { a().send() }", "fn odd() { made!().send() }"];

/// The state that the build read, where it led both calls to one method.
fn built(state: &State) -> Graph {
    bound(graph(state), &CALLS, |graph, call| {
        let target = graph.symbol("post/src/mail.rs#Mail::send()");
        build(
            "debug",
            "1",
            graph.reference("post/src/run.rs", call, "send"),
            target,
        )
    })
}

fn bound(graph: Graph, calls: &[&str], word: impl Fn(&Graph, &str) -> Binding) -> Graph {
    let words = calls.iter().map(|call| word(&graph, call)).collect();
    graph.bound(words)
}

/// Where the two calls lead in the changed state.
fn both(base: &Graph, now: &Graph, unheld: Unheld) -> [Told; 2] {
    let over = OverBase::new(&now.reader, &base.reader, unheld);
    let engine = Engine::new(&over, &Endless);
    CALLS.map(|call| {
        let reference = now.reference("post/src/run.rs", call, "send");
        now.words(&engine.target_of(reference).unwrap())
    })
}

#[test]
fn a_word_of_a_build_is_proven_until_something_changed_that_its_place_can_depend_on() {
    let proven = || told(&["proven post/src/mail.rs#Mail::send()"], &[]);
    let candidate = || {
        let gaps = [GapReason::DynamicName, GapReason::BaseMoved];
        told(&["possible post/src/mail.rs#Mail::send()"], &gaps)
    };
    let unbound = || told(&[], &[GapReason::DynamicName, GapReason::NoSemanticIndex]);
    let holds = || [proven(), proven()];
    let moved = || [proven(), candidate()];
    let fax = || told(&["proven post/src/mail.rs#Fax::send()"], &[]);
    let none = Unheld::default;
    let first = state();
    let another = |change: fn(&mut State)| {
        let mut state = first.clone();
        change(&mut state);
        state
    };
    for (what, now, unheld, expected) in [
        ("nothing", first.clone(), none(), holds()),
        (
            "the type that a third file gives",
            another(|now| now.desk = ("Fax", "1")),
            none(),
            [fax(), candidate()],
        ),
        (
            "a body of a third file",
            another(|now| now.desk = ("Mail", "2")),
            none(),
            holds(),
        ),
        (
            "a new file of the package",
            another(|now| now.more = Some("more")),
            none(),
            moved(),
        ),
        (
            "a package that it is not built from",
            another(|now| now.spare = "2"),
            none(),
            holds(),
        ),
        (
            "a package that it is built from",
            another(|now| now.kit = ("2", "1")),
            none(),
            moved(),
        ),
        (
            "a body that alone says which type it gives",
            another(|now| now.kit = ("1", "2")),
            none(),
            moved(),
        ),
        (
            "a file of no package",
            another(|now| now.script = "2"),
            none(),
            moved(),
        ),
        (
            "the lock file",
            another(|now| now.packages[2].dependencies = vec![a_dependency("far", &[])]),
            none(),
            moved(),
        ),
        (
            "a manifest in what no package says",
            first.clone(),
            Unheld {
                manifests: true,
                ..none()
            },
            moved(),
        ),
        (
            "a file of the package that is too large to be read",
            first.clone(),
            Unheld {
                files: vec![path("post/src/large.rs")],
                ..none()
            },
            moved(),
        ),
        (
            "the file that it led to",
            another(|now| now.mail = "2"),
            none(),
            [proven(), unbound()],
        ),
        (
            "the file that it stands in",
            another(|now| now.run = "2"),
            none(),
            [proven(), unbound()],
        ),
    ] {
        assert_eq!(
            both(&built(&first), &graph(&now), unheld),
            expected,
            "{what}"
        );
    }
}

/// Which packages the place depends on is not said by manifests alone.
#[test]
fn a_package_that_an_import_leads_to_or_that_nothing_tells_apart_can_change_a_place() {
    let spared = |state: &State| {
        let mut now = state.clone();
        now.spare = "2";
        let [_, odd] = both(&built(state), &graph(&now), Unheld::default());
        odd.0
    };
    let mut imports = state();
    imports.imports = Some("spare::src");
    let mut whole = state();
    whole.packages.clear();
    let candidate = ["possible post/src/mail.rs#Mail::send()"];
    assert_eq!(spared(&imports), candidate);
    assert_eq!(spared(&whole), candidate);
    assert_eq!(spared(&state()), ["proven post/src/mail.rs#Mail::send()"]);
}

/// While the word holds, the place is no use of a method of this name here.
#[test]
fn a_place_that_a_build_led_outside_can_be_a_use_again_when_the_code_has_moved() {
    let first = state();
    let base = bound(graph(&first), &CALLS[1..], |graph, call| {
        let reference = graph.reference("post/src/run.rs", call, "send");
        build_outside("debug", "1", reference, far_send("letters", "1"))
    });
    let unresolved = |now: &Graph| {
        let over = OverBase::new(&now.reader, &base.reader, Unheld::default());
        let engine = Engine::new(&over, &Endless);
        let fax = now.symbol("post/src/mail.rs#Fax::send()");
        engine.uses_of(fax, None, 100).unwrap().unresolved.len()
    };
    assert_eq!(unresolved(&graph(&first)), 0);
    let mut now = first.clone();
    now.kit = ("2", "1");
    assert_eq!(unresolved(&graph(&now)), 1);
}
