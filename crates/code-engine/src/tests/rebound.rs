//! What is told of a name that its own file may bind to something else.

use yw_code_model::evidence::Confidence;
use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Term, TermKind};

use super::support::{
    Graph, Repository, Told, calling, declared, imported, member, named, path, result_of,
    stands_under, told, tree,
};

const LIB: &str = "\
fn send() { 1 }
fn keep() { 2 }
fn loose() { 3 }
class Store { fn open() { 4 } }
class Shop { fn open() { 5 } fn make() { 6 } }
class Own extends Shop { fn shut() { 7 } }
class Bus { fn later() { 8 } fn stay() { 9 } box: Store fn sort() { 10 } }
const held = keep;
const shelf: Store;
const over = { send() { 11 } };
const api = { send() { 12 } ...over };
";

fn local(name: &str) -> NamePath {
    leads_to(tree("src::lib"), name, NameGround::SameFile)
}

fn brought(name: &str) -> NamePath {
    imported(tree("src::lib"), name)
}

/// `send`, `loose`, `held`, `shelf`, `Shop`, `Bus::later`, `Bus::box` and `api::send` are given
/// something else in their file.
fn world() -> Repository {
    let line = |start: &str| LIB.lines().find(|line| line.starts_with(start)).unwrap();
    Repository::default().file("src/lib.ts", "src::lib", LIB, |file| {
        use DeclarationKind::{Constant, Field, Function, Method, Type};
        let store = || named(local("Store"));
        let send = file.declare(Function, line("fn send"), "send");
        send.result = store();
        send.rebound = true;
        file.declare(Function, line("fn keep"), "keep").result = store();
        file.declare(Function, line("fn loose"), "loose").rebound = true;
        file.declare(Type, line("class Store"), "Store");
        file.declare(Method, "fn open() { 4 }", "open");
        file.declare(Type, line("class Shop"), "Shop").rebound = true;
        file.declare(Method, "fn open() { 5 }", "open");
        file.declare(Method, "fn make() { 6 }", "make").on_type = true;
        let own = file.declare(Type, line("class Own"), "Own");
        stands_under(own, SupertypeRole::Extends, local("Shop"));
        file.declare(Method, "fn shut() { 7 }", "shut");
        file.declare(Type, line("class Bus"), "Bus");
        let later = file.declare(Method, "fn later() { 8 }", "later");
        later.result = store();
        later.rebound = true;
        file.declare(Method, "fn stay() { 9 }", "stay");
        file.declare(Method, "fn sort() { 10 }", "sort").on_type = true;
        let field = file.declare(Field, "box: Store", "box");
        field.result = store();
        field.rebound = true;
        let held = file.declare(Constant, line("const held"), "held");
        held.result = declared(TermKind::ValueOf(local("keep")));
        held.rebound = true;
        let shelf = file.declare(Constant, line("const shelf"), "shelf");
        shelf.result = store();
        shelf.rebound = true;
        file.declare(Type, "const over = { send() { 11 } }", "over");
        file.declare(Method, "send() { 11 }", "send").on_type = true;
        let api = file.declare(Type, "const api = { send() { 12 } ...over }", "api");
        stands_under(api, SupertypeRole::Mixes, local("over"));
        let own = file.declare(Method, "send() { 12 }", "send");
        own.on_type = true;
        own.rebound = true;
    })
}

fn asked(role: ReferenceRole, name: &str, target: Target) -> Graph {
    world()
        .file("src/ask.ts", "src::ask", name, |file: &mut FactsBuilder| {
            file.refer(role, name, name, target);
        })
        .graph()
}

fn told_of(role: ReferenceRole, name: &str, target: Target) -> Told {
    asked(role, name, target).told("src/ask.ts", name, name)
}

fn proven(label: &str) -> Told {
    told(&[&format!("proven src/lib.ts#{label}")], &[])
}

fn possible(label: &str, reason: GapReason) -> Told {
    told(&[&format!("possible src/lib.ts#{label}")], &[reason])
}

fn value_of(name: &str) -> Term {
    declared(TermKind::ValueOf(brought(name)))
}

fn class(name: &str) -> Term {
    declared(TermKind::Class(Box::new(named(brought(name)))))
}

#[test]
fn a_call_of_a_name_that_may_be_bound_anew_proves_nothing() {
    use GapReason::DynamicRegistration;
    let called = |name: &str| told_of(ReferenceRole::Call, name, Target::Path(brought(name)));
    assert_eq!(called("send"), possible("send()", DynamicRegistration));
    assert_eq!(called("Shop"), possible("Shop", DynamicRegistration));
    assert_eq!(called("keep"), proven("keep()"));

    let bus = |name: &str| {
        told_of(
            ReferenceRole::Call,
            name,
            member(named(brought("Bus")), name),
        )
    };
    assert_eq!(bus("later"), possible("Bus::later()", DynamicRegistration));
    assert_eq!(bus("stay"), proven("Bus::stay()"));

    // What is spread in an object behind a member runs in its place.
    let sent = told_of(ReferenceRole::Call, "send", member(value_of("api"), "send"));
    let both = [
        "possible src/lib.ts#api::send()",
        "possible src/lib.ts#over::send()",
    ];
    assert_eq!(
        sent,
        told(&both, &[DynamicRegistration, GapReason::SeveralTargets])
    );
}

#[test]
fn the_gap_stands_where_the_name_is_declared() {
    let graph = asked(ReferenceRole::Call, "send", Target::Path(brought("send")));
    let resolution = graph.resolution("src/ask.ts", "send", "send");
    let [gap] = resolution.gaps.as_slice() else {
        panic!("one gap and not {:?}", resolution.gaps);
    };
    assert_eq!(gap.path, Some(path("src/lib.ts")));
    let at = graph.offset("src/lib.ts", "fn send() { 1 }", "send");
    assert_eq!(gap.site.unwrap().span.start, at);
    assert_eq!(gap.detail.as_deref(), Some("send"));
}

#[test]
fn a_name_that_is_only_read_or_brought_in_is_used_whatever_it_stands_for() {
    for role in [
        ReferenceRole::Import,
        ReferenceRole::Value,
        ReferenceRole::Type,
    ] {
        let read = told_of(role, "Shop", Target::Path(brought("Shop")));
        assert_eq!(read, proven("Shop"), "{role:?}");
    }
    let taken = member(named(brought("Bus")), "later");
    assert_eq!(
        told_of(ReferenceRole::Value, "later", taken),
        proven("Bus::later()")
    );
}

#[test]
fn what_is_taken_of_a_name_that_may_be_bound_anew_is_only_possible() {
    use GapReason::{DynamicRegistration, NotStated};
    let later = calling(named(brought("Bus")), "later");
    for (receiver, name, expected) in [
        // What calling it gives is what its text says, if nothing else stands there.
        (
            result_of(brought("send")),
            "open",
            possible("Store::open()", NotStated),
        ),
        (result_of(brought("keep")), "open", proven("Store::open()")),
        (
            result_of(brought("Shop")),
            "open",
            possible("Shop::open()", NotStated),
        ),
        (later, "open", possible("Store::open()", NotStated)),
        (
            result_of(brought("held")),
            "open",
            possible("Store::open()", NotStated),
        ),
        (
            result_of(brought("loose")),
            "open",
            told(&[], &[GapReason::UnresolvedName]),
        ),
        // The value itself may be another one.
        (
            value_of("Shop"),
            "make",
            possible("Shop::make()", DynamicRegistration),
        ),
        (
            class("Shop"),
            "make",
            possible("Shop::make()", DynamicRegistration),
        ),
        // What a field or a constant is stated to hold covers every value that it is given.
        (value_of("shelf"), "open", proven("Store::open()")),
        (
            declared(TermKind::Member {
                receiver: Box::new(named(brought("Bus"))),
                name: "box".to_owned(),
            }),
            "open",
            proven("Store::open()"),
        ),
        (class("Bus"), "sort", proven("Bus::sort()")),
        // A type means what is declared.
        (named(brought("Shop")), "open", proven("Shop::open()")),
        // Whoever extends the class extends what the name stands for then.
        (
            named(brought("Own")),
            "open",
            possible("Shop::open()", DynamicRegistration),
        ),
        (named(brought("Own")), "shut", proven("Own::shut()")),
    ] {
        let words = format!("{receiver:?} {name}");
        let told_of = told_of(ReferenceRole::Call, name, member(receiver, name));
        assert_eq!(told_of, expected, "{words}");
    }
}

#[test]
fn a_class_stands_only_possibly_under_one_whose_name_may_be_bound_anew() {
    let extended = told_of(
        ReferenceRole::Supertype,
        "Shop",
        Target::Path(brought("Shop")),
    );
    assert_eq!(extended, possible("Shop", GapReason::DynamicRegistration));

    let graph = world().graph();
    let below = |name: &str| {
        let symbol = graph.symbol(&format!("src/lib.ts#{name}"));
        let below = graph.engine().implementations_of(symbol).unwrap();
        let told = below
            .iter()
            .map(|one| (one.declaration.qualified.clone(), one.confidence));
        told.collect::<Vec<_>>()
    };
    assert_eq!(below("Shop"), [("Own".to_owned(), Confidence::Possible)]);
}
