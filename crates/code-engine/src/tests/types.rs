//! The types of values: checks, collections, bounds, circles and limits.

use yw_code_model::answer::{Answer, Found, TypeAnswer};
use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;
use yw_code_model::place::Span;
use yw_code_model::reader::GraphReader;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::support::{
    Graph, Repository, Told, a_dependency, a_package, calling, declared, imported, member, named,
    namespace, null, package_module, path, result_of, stands_under, told, tree, union, with_origin,
    word,
};

fn own(name: &str) -> NamePath {
    leads_to(namespace("Acme"), name, NameGround::SameModule)
}

fn of(name: &str) -> Term {
    named(own(name))
}

fn builtin(name: &str) -> Term {
    declared(TermKind::Builtin(name.to_owned()))
}

/// A type that the language itself brings, or one that some file declares, with arguments.
fn generic(path: NamePath, arguments: Vec<Term>) -> Term {
    declared(TermKind::Named { path, arguments })
}

fn of_the_language(name: &str) -> NamePath {
    NamePath {
        candidates: Vec::new(),
        written: name.to_owned(),
    }
}

fn without(term: Term, removed: Term) -> Term {
    declared(TermKind::Without {
        term: Box::new(term),
        removed: Box::new(removed),
    })
}

fn only(term: Term, kept: Term) -> Term {
    declared(TermKind::Only {
        term: Box::new(term),
        kept: Box::new(kept),
    })
}

const TYPES: &str = "\
class Store { fn open() { 1 } }
class Shop { fn open() { 2 } }
class Leaf extends Store { fn leaf() { 3 } }
interface Finder { fn find() { 4 } }
class Bag { fn pick() { 5 } fn send() { 6 } }
interface Mail { fn send() { 7 } }
";

fn declare_types(file: &mut FactsBuilder) {
    use DeclarationKind::{Interface, Method, Type};
    let line = |start: &str| TYPES.lines().find(|line| line.starts_with(start)).unwrap();
    file.declare(Type, line("class Store"), "Store");
    file.declare(Method, "fn open() { 1 }", "open");
    file.declare(Type, line("class Shop"), "Shop");
    file.declare(Method, "fn open() { 2 }", "open");
    let leaf = file.declare(Type, line("class Leaf"), "Leaf");
    stands_under(leaf, SupertypeRole::Extends, own("Store"));
    file.declare(Method, "fn leaf() { 3 }", "leaf");
    file.declare(Interface, line("interface Finder"), "Finder");
    file.declare(Method, "fn find() { 4 }", "find");
    file.declare(Type, line("class Bag"), "Bag");
    file.declare(Method, "fn pick() { 5 }", "pick").result = parameter(&["Mail"]);
    file.declare(Method, "fn send() { 6 }", "send");
    file.declare(Interface, line("interface Mail"), "Mail");
    file.declare(Method, "fn send() { 7 }", "send");
}

fn parameter(bounds: &[&str]) -> Term {
    declared(TermKind::Parameter {
        name: "T".to_owned(),
        bounds: bounds
            .iter()
            .map(|bound| match bound.strip_prefix("far ") {
                Some(name) => imported(namespace("Far"), name),
                None => own(bound),
            })
            .collect(),
    })
}

/// The types beside a file that calls a member of a local variable of this type.
fn world(term: Term, name: &str) -> Graph {
    let text = format!("fn ask(x) {{ x.{name}(); }}");
    Repository::default()
        .file("types.php", "Acme", TYPES, declare_types)
        .file("ask.php", "Acme", &text, |file| {
            file.declare(DeclarationKind::Function, &text, "ask");
            file.local("x.", "x", term.clone());
            file.refer(
                ReferenceRole::Call,
                &format!("x.{name}"),
                name,
                member(term, name),
            );
        })
        .graph()
}

fn called(term: Term, name: &str) -> Told {
    world(term, name).told("ask.php", &format!("x.{name}"), name)
}

fn type_at(graph: &Graph, at: &str, piece: &str, name: &str) -> Answer<TypeAnswer> {
    graph
        .engine()
        .type_at(&path(at), graph.offset(at, piece, name))
        .unwrap()
}

/// The variants in words, sorted, and the reasons of the gaps.
fn variants(answer: &Answer<TypeAnswer>) -> Told {
    let mut names: Vec<String> = answer
        .result
        .variants
        .iter()
        .map(|variant| format!("{} {}", word(variant.confidence), variant.name))
        .collect();
    names.sort();
    (names, answer.gaps().iter().map(|gap| gap.reason).collect())
}

fn type_of(term: Term) -> Told {
    variants(&type_at(&world(term, "open"), "ask.php", "x.", "x"))
}

#[test]
fn a_check_for_null_takes_null_away_inside_its_branch_and_nowhere_else() {
    let shelf = "interface Finder { fn find(): Store|null; }\nclass Store {}";
    let cart = "\
fn total(finder: Finder) {
  store = finder.find();
  if (store !== null) { inside(store); }
  after(store);
}";
    let graph = Repository::default()
        .file("shelf.php", "Acme", shelf, |file| {
            let finder = "interface Finder { fn find(): Store|null; }";
            file.declare(DeclarationKind::Interface, finder, "Finder");
            let mut store = of("Store");
            store.at = Some(file.span("Store|"));
            let mut nothing = null();
            nothing.at = Some(file.span("null"));
            let piece = "fn find(): Store|null;";
            file.declare(DeclarationKind::Method, piece, "find").result =
                union(vec![store, nothing]);
            file.declare(DeclarationKind::Type, "class Store {}", "Store");
        })
        .file("cart.php", "Acme", cart, |file| {
            file.declare(DeclarationKind::Function, cart, "total");
            let mut finder = of("Finder");
            finder.at = Some(file.span("Finder"));
            let mut found = calling(finder, "find");
            found.at = Some(file.span("finder.find()"));
            let mut checked = without(found.clone(), null());
            checked.at = Some(file.span("store !== null"));
            file.local("inside(store)", "store", checked);
            file.local("after(store)", "store", found);
        })
        .graph();

    let inside = type_at(&graph, "cart.php", "inside(store)", "store");
    assert_eq!(inside.found(), Found::Yes);
    assert_eq!(variants(&inside), told(&["proven Store"], &[]));
    let told_steps: Vec<(StepKind, &str, u32)> = inside
        .result
        .steps
        .iter()
        .map(|step| (step.what, step.path.as_str(), step.site.span.start))
        .collect();
    let at = |file: &str, piece: &str| graph.offset(file, piece, piece);
    assert_eq!(
        told_steps,
        [
            (StepKind::Type, "cart.php", at("cart.php", "Finder")),
            (StepKind::SameModule, "cart.php", at("cart.php", "Finder")),
            (
                StepKind::Member,
                "cart.php",
                at("cart.php", "finder.find()")
            ),
            (
                StepKind::Result,
                "cart.php",
                at("cart.php", "finder.find()")
            ),
            (StepKind::Type, "shelf.php", at("shelf.php", "Store|")),
            (StepKind::SameModule, "shelf.php", at("shelf.php", "Store|")),
            (
                StepKind::Narrowed,
                "cart.php",
                at("cart.php", "store !== null")
            ),
        ]
    );
    let store = inside.result.variants[0].address.as_ref().unwrap();
    assert_eq!(
        (store.path.as_str(), store.qualified.as_str()),
        ("shelf.php", "Store")
    );

    let after = type_at(&graph, "cart.php", "after(store)", "store");
    assert_eq!(
        variants(&after),
        told(&["proven Store", "proven null"], &[])
    );
    assert_eq!(after.result.steps.len(), 4);
    let last = |name: &str| {
        let variant = after.result.variants.iter().find(|one| one.name == name);
        variant.unwrap().steps.last().unwrap().site.span.start
    };
    assert_eq!(last("null"), at("shelf.php", "null"));
    assert_eq!(last("Store"), at("shelf.php", "Store|"));
}

#[test]
fn results_that_rest_on_each_other_end_where_the_circle_closes() {
    let text = "\
fn left() { return right(); }
fn right() { return left(); }
fn ask() { x = left(); x.open(); }";
    let result = |file: &mut FactsBuilder, piece: &str, name: &str| {
        let at = file.span(piece);
        let mut term = with_origin(Origin::Inferred, result_of(own(name)).kind);
        term.at = Some(at);
        term
    };
    let graph = Repository::default()
        .file("cycle.php", "Acme", text, |file| {
            let right = result(file, "right()", "right");
            let left = result(file, "left(); }", "left");
            let line = |start: &str| text.lines().find(|line| line.starts_with(start)).unwrap();
            file.declare(DeclarationKind::Function, line("fn left"), "left")
                .result = right;
            file.declare(DeclarationKind::Function, line("fn right"), "right")
                .result = left;
            file.declare(DeclarationKind::Function, line("fn ask"), "ask");
            let mut asked = result_of(own("left"));
            asked.at = Some(file.span("left(); x"));
            file.local("x.open", "x", asked.clone());
            file.refer(ReferenceRole::Call, "x.open", "open", member(asked, "open"));
        })
        .graph();
    let answer = type_at(&graph, "cycle.php", "x.open", "x");
    assert_eq!(answer.found(), Found::Incomplete);
    assert_eq!(variants(&answer), told(&[], &[GapReason::TypeCycle]));
    let closes = graph.offset("cycle.php", "left(); }", "left");
    let gap = &answer.gaps()[0];
    assert_eq!(gap.path, Some(path("cycle.php")));
    assert_eq!(gap.site.unwrap().span.start, closes);
    let results: Vec<String> = answer
        .result
        .steps
        .iter()
        .filter(|step| step.what == StepKind::Result)
        .filter_map(|step| step.address.as_ref().map(|to| to.qualified.clone()))
        .collect();
    assert_eq!(results, ["left", "right"]);
    assert_eq!(
        graph.told("cycle.php", "x.open", "open"),
        told(&[], &[GapReason::TypeCycle])
    );
}

#[test]
fn a_check_takes_away_or_keeps_a_type_with_all_that_stands_under_it() {
    let either = || union(vec![of("Store"), of("Shop"), null()]);
    let gone = || named(imported(namespace("Far"), "Gone"));
    let unknown = || Term::unknown(GapReason::UnknownReceiver, None);
    for (term, expected) in [
        (
            without(either(), null()),
            told(&["possible Shop", "possible Store"], &[]),
        ),
        (
            without(either(), of("Shop")),
            told(&["proven Store", "proven null"], &[]),
        ),
        (
            without(union(vec![of("Leaf"), of("Shop")]), of("Store")),
            told(&["proven Shop"], &[]),
        ),
        (
            without(union(vec![of("Store"), of("Shop")]), of("Leaf")),
            told(&["possible Shop", "possible Store"], &[]),
        ),
        (only(either(), of("Shop")), told(&["proven Shop"], &[])),
        (only(either(), null()), told(&["proven null"], &[])),
        (only(of("Store"), of("Leaf")), told(&["proven Leaf"], &[])),
        (only(of("Leaf"), of("Store")), told(&["proven Leaf"], &[])),
        (only(unknown(), of("Shop")), told(&["proven Shop"], &[])),
        (
            only(of("Shop"), of("Finder")),
            told(&["proven Shop & Finder"], &[]),
        ),
        (only(of("Store"), of("Shop")), told(&["proven Shop"], &[])),
        (
            only(of("Shop"), gone()),
            told(&["possible Shop"], &[GapReason::UnresolvedName]),
        ),
        (
            only(union(vec![builtin("int"), of("Shop")]), builtin("int")),
            told(&["proven int"], &[]),
        ),
    ] {
        let words = format!("{term:?}");
        assert_eq!(type_of(term), expected, "{words}");
    }
}

#[test]
fn a_type_over_the_checked_one_stays_itself_where_the_graph_does_not_hold_the_checked_one() {
    let text = "\
class Kind extends Gone, str {}
class Size extends Kind {}
class Case extends dict {}
class Odd extends Gone {}
class Node extends Model {}";
    let far = |name: &str| imported(package_module("far", ""), name);
    let types_of = |term: Term| {
        let mut package = a_package("own", Ecosystem::composer(), "");
        package.dependencies = vec![a_dependency("far", &[])];
        let gone = || imported(namespace("Far"), "Gone");
        let graph = Repository::default()
            .package(package)
            .file("types.php", "Acme", TYPES, declare_types)
            .file("over.php", "Acme", text, |file| {
                for (line, bases) in text.lines().zip([
                    vec![gone(), of_the_language("str")],
                    vec![own("Kind")],
                    vec![of_the_language("dict")],
                    vec![gone()],
                    vec![far("Model")],
                ]) {
                    let name = line.split(' ').nth(1).unwrap();
                    let over = file.declare(DeclarationKind::Type, line, name);
                    for base in bases {
                        stands_under(over, SupertypeRole::Extends, base);
                    }
                }
            })
            .file("ask.php", "Acme", "x", |file| file.local("x", "x", term))
            .graph();
        variants(&type_at(&graph, "ask.php", "x", "x"))
    };
    let dict = || generic(of_the_language("dict"), Vec::new());
    let model = || named(far("Model"));
    let beside_a_shop = |name: &str| union(vec![of(name), of("Shop")]);
    let told_of = [
        ("Size is a str", only(of("Size"), builtin("str"))),
        ("Case is a dict", only(of("Case"), dict())),
        ("Node is a Model", only(of("Node"), model())),
        // What it extends is not known, and it is what its text says all the same.
        ("Odd is a str", only(of("Odd"), builtin("str"))),
        (
            "Size is no str",
            without(beside_a_shop("Size"), builtin("str")),
        ),
        ("Node is no Model", without(beside_a_shop("Node"), model())),
    ]
    .map(|(check, term)| (check, types_of(term)));
    assert_eq!(
        told_of,
        [
            ("Size is a str", told(&["proven Size"], &[])),
            ("Case is a dict", told(&["proven Case"], &[])),
            ("Node is a Model", told(&["proven Node"], &[])),
            ("Odd is a str", told(&["proven Odd"], &[])),
            ("Size is no str", told(&["proven Shop"], &[])),
            ("Node is no Model", told(&["proven Shop"], &[])),
        ]
    );
}

#[test]
fn what_a_collection_or_a_promise_holds_is_its_argument_and_is_proven_only_of_the_language() {
    let element = |term: Term| declared(TermKind::Element(Box::new(term)));
    let awaited = |term: Term| declared(TermKind::Awaited(Box::new(term)));
    let place = |term: Term, at: u32| {
        let of = Box::new(term);
        declared(TermKind::Place { of, at })
    };
    let row = || {
        generic(
            of_the_language("[_, _]"),
            vec![of("Store"), of("Shop"), of("Shop")],
        )
    };
    let far = || imported(namespace("Far"), "Many");
    let gap = &[GapReason::UnknownReceiver][..];
    for (term, expected) in [
        (
            element(generic(of_the_language("Array"), vec![of("Store")])),
            told(&["proven Store"], &[]),
        ),
        (
            awaited(generic(of_the_language("Promise"), vec![of("Store")])),
            told(&["proven Store"], &[]),
        ),
        // Of several arguments the first is what is held only where the type is known for it.
        (
            element(generic(
                of_the_language("Map"),
                vec![of("Store"), of("Shop")],
            )),
            told(&[], gap),
        ),
        (
            element(generic(
                of_the_language("Generator"),
                vec![of("Store"), of("Shop"), of("Shop")],
            )),
            told(&["possible Store"], &[GapReason::NotStated]),
        ),
        // What stands in a map at a number may be the value and not the key.
        (
            place(
                generic(of_the_language("dict"), vec![of("Store"), of("Shop")]),
                0,
            ),
            told(&[], gap),
        ),
        (
            element(generic(far(), vec![of("Store")])),
            told(&["possible Store"], &[GapReason::NotStated]),
        ),
        (
            awaited(of("Store")),
            told(&["possible Store"], &[GapReason::NotStated]),
        ),
        // A row of a fixed length has a type for each of its places.
        (place(row(), 1), told(&["proven Shop"], &[])),
        (place(row(), 3), told(&[], gap)),
        (
            element(row()),
            told(&["possible Shop", "possible Store"], &[]),
        ),
        (
            place(generic(of_the_language("Array"), vec![of("Store")]), 1),
            told(&["proven Store"], &[]),
        ),
        (element(of("Store")), told(&[], gap)),
        (element(builtin("int")), told(&[], gap)),
    ] {
        let words = format!("{term:?}");
        assert_eq!(type_of(term), expected, "{words}");
    }
}

#[test]
fn a_parameter_has_the_members_of_all_its_bounds_where_it_is_declared() {
    let mail = |confidence: &str, gaps: &[GapReason]| {
        told(&[&format!("{confidence} types.php#Mail::send()")], gaps)
    };
    let far = "far Copy";
    for (bounds, name, expected) in [
        (&["Mail"][..], "send", mail("proven", &[])),
        (&["Mail", far], "send", mail("proven", &[])),
        (
            &["Mail", "Bag"],
            "send",
            told(
                &[
                    "possible types.php#Bag::send()",
                    "possible types.php#Mail::send()",
                ],
                &[GapReason::SeveralTargets],
            ),
        ),
        (
            &["Mail", far],
            "gone",
            told(&[], &[GapReason::UnresolvedName, GapReason::MemberNotHere]),
        ),
        (&[], "send", told(&[], &[GapReason::UnknownReceiver])),
    ] {
        assert_eq!(
            called(parameter(bounds), name),
            expected,
            "{bounds:?} {name}"
        );
    }
    // Whoever holds a bag knows what it was made for, and this graph does not.
    assert_eq!(
        called(calling(of("Bag"), "pick"), "send"),
        mail("possible", &[GapReason::NotStated])
    );
}

#[test]
fn an_evaluation_ends_for_a_long_chain_and_for_a_wide_union() {
    let text: String = (0..1000)
        .map(|n| format!("fn f{n}() {{ {n} }}\n"))
        .collect();
    let graph = |last: usize, term: Term| {
        Repository::default()
            .file("types.php", "Acme", TYPES, declare_types)
            .file("chain.php", "Acme", &text, |file| {
                for n in 0..last {
                    let name = format!("f{n}");
                    let next = if n + 1 == last {
                        of("Store")
                    } else {
                        result_of(own(&format!("f{}", n + 1)))
                    };
                    let piece = format!("fn f{n}() {{ {n} }}");
                    file.declare(DeclarationKind::Function, &piece, &name)
                        .result = next;
                }
            })
            .file("ask.php", "Acme", "x.open()", |file| {
                file.refer(
                    ReferenceRole::Call,
                    "x.open()",
                    "open",
                    member(term, "open"),
                );
            })
            .graph()
    };
    let start = || result_of(own("f0"));
    let open = |graph: Graph| graph.told("ask.php", "x.open()", "open");
    assert_eq!(
        open(graph(20, start())),
        told(&["proven types.php#Store::open()"], &[])
    );
    assert_eq!(
        open(graph(1000, start())),
        told(&[], &[GapReason::TermTooLarge])
    );
    let wide = union((0..60).map(|n| result_of(own(&format!("f{n}")))).collect());
    let (targets, gaps) = open(graph(60, wide));
    assert!(targets.iter().all(|target| target.starts_with("possible")));
    assert_eq!(gaps, [GapReason::TermTooLarge]);
}

#[test]
fn a_type_is_told_of_a_definition_a_use_and_a_local_variable() {
    let text = "class Cart { size: Store; } fn make(cart) { make(); cart.size; cart }";
    let graph = Repository::default()
        .file("types.php", "Acme", TYPES, declare_types)
        .file("cart.php", "Acme", text, |file| {
            file.declare(DeclarationKind::Type, "class Cart { size: Store; }", "Cart");
            file.declare(DeclarationKind::Field, "size: Store;", "size")
                .result = of("Store");
            let make = "fn make(cart) { make(); cart.size; cart }";
            file.declare(DeclarationKind::Function, make, "make").result = of("Shop");
            let call = Target::Path(own("make"));
            file.refer(ReferenceRole::Call, "{ make()", "make", call);
            let size = member(of("Cart"), "size");
            file.refer(ReferenceRole::Field, "cart.size", "size", size);
            file.local("; cart }", "cart", of("Cart"));
        })
        .graph();
    for (piece, name, expected) in [
        ("class Cart", "Cart", "proven Cart"),
        ("size: Store", "size", "proven Store"),
        ("fn make", "make", "proven Shop"),
        ("{ make()", "make", "proven Shop"),
        ("cart.size", "size", "proven Store"),
        ("; cart }", "cart", "proven Cart"),
    ] {
        let answer = type_at(&graph, "cart.php", piece, name);
        assert_eq!(variants(&answer), told(&[expected], &[]), "{piece}");
    }
}

#[test]
fn a_place_without_a_name_has_no_type_and_says_that_nothing_stands_there() {
    let graph = world(of("Store"), "open");
    let answer = type_at(&graph, "ask.php", "{ x", "{");
    assert_eq!(answer.found(), Found::Incomplete);
    assert_eq!(variants(&answer), told(&[], &[GapReason::UnresolvedName]));
    assert!(answer.gaps()[0].detail.is_some());
    let start = graph.offset("ask.php", "{ x", "{");
    assert_eq!(answer.result.at.site.span, Span { start, end: start });
}

const HELD: &str = "\
class Store { def save() }
class Holder { Kind = Store }
Late = Store
Named: TypeAlias = Store
class Kid(Holder.Kind) { }
class Second(Named) { }
";

#[test]
fn a_type_of_python_that_a_field_or_a_variable_holds_is_a_type_and_a_base_like_any_other() {
    use DeclarationKind::{Alias, Constant, Field, Method, Type};
    let local = |name: &str| leads_to(tree("names"), name, NameGround::SameFile);
    let kind = || imported(tree("names::Holder"), "Kind");
    let store = || with_origin(Origin::Inferred, TermKind::ValueOf(local("Store")));
    let ask = "def ask(it): it.save()";
    let told_of = [
        ("a field", kind()),
        ("a variable", imported(tree("names"), "Late")),
        ("a class below it", imported(tree("names"), "Kid")),
        (
            "a class below another name of the type",
            imported(tree("names"), "Second"),
        ),
    ]
    .map(|(what, path)| {
        let graph = Repository::default()
            .file("names.py", "names", HELD, |file| {
                let line = |start: &str| HELD.lines().find(|line| line.starts_with(start)).unwrap();
                file.declare(Type, line("class Store"), "Store");
                file.declare(Method, "def save()", "save");
                file.declare(Type, line("class Holder"), "Holder");
                file.declare(Field, "Kind = Store", "Kind").result = store();
                file.declare(Constant, line("Late"), "Late").result = store();
                let kid = file.declare(Type, line("class Kid"), "Kid");
                stands_under(kid, SupertypeRole::Extends, kind());
                file.declare(Alias, line("Named"), "Named").result = named(local("Store"));
                let second = file.declare(Type, line("class Second"), "Second");
                stands_under(second, SupertypeRole::Extends, local("Named"));
            })
            .file("ask.py", "ask", ask, |file| {
                file.declare(DeclarationKind::Function, ask, "ask");
                let save = member(named(path), "save");
                file.refer(ReferenceRole::Call, "it.save()", "save", save);
            })
            .graph();
        (what, graph.told("ask.py", "it.save()", "save"))
    });
    // The text gives the name a value, and does not state its type.
    let store = || {
        told(
            &["possible names.py#Store::save()"],
            &[GapReason::NotStated],
        )
    };
    assert_eq!(
        told_of,
        [
            ("a field", store()),
            ("a variable", store()),
            ("a class below it", store()),
            (
                "a class below another name of the type",
                told(&["proven names.py#Store::save()"], &[]),
            ),
        ]
    );
}

const PASSED_OVER: &str = "\
class Store { def save() }
class Other { def run() }
def typed() -> type[Store]
Late = Store
Made = typed()
Told: type[Store] = pick()
class ByLate(Late, Other) { }
class ByMade(Made, Other) { }
class ByTold(Told, Other) { }
class Alone(Made) { }
";

/// A function may give a class below the one that it states, and a variable another one than the text
/// gives it first.
#[test]
fn a_base_that_a_variable_holds_leaves_a_doubt_where_it_is_passed_over() {
    use DeclarationKind::{Constant, Function, Method, Type};
    let local = |name: &str| leads_to(tree("names"), name, NameGround::SameFile);
    let ask = "def ask(it): it.run()";
    let told_of = ["ByLate", "ByMade", "ByTold", "Alone"].map(|name| {
        let graph = Repository::default()
            .file("names.py", "names", PASSED_OVER, |file| {
                let line = |start: &str| {
                    let mut lines = PASSED_OVER.lines();
                    lines.find(|line| line.starts_with(start)).unwrap()
                };
                file.declare(Type, line("class Store"), "Store");
                file.declare(Method, "def save()", "save");
                file.declare(Type, line("class Other"), "Other");
                file.declare(Method, "def run()", "run");
                let stated = || declared(TermKind::Class(Box::new(named(local("Store")))));
                file.declare(Function, line("def typed"), "typed").result = stated();
                file.declare(Constant, line("Told"), "Told").result = stated();
                file.declare(Constant, line("Late"), "Late").result =
                    with_origin(Origin::Inferred, TermKind::ValueOf(local("Store")));
                file.declare(Constant, line("Made"), "Made").result =
                    with_origin(Origin::Inferred, result_of(local("typed")).kind);
                for (start, bases) in [
                    ("ByLate", &["Late", "Other"][..]),
                    ("ByMade", &["Made", "Other"]),
                    ("ByTold", &["Told", "Other"]),
                    ("Alone", &["Made"]),
                ] {
                    let class = file.declare(Type, line(&format!("class {start}")), start);
                    for base in bases {
                        stands_under(class, SupertypeRole::Extends, local(base));
                    }
                }
            })
            .file("ask.py", "ask", ask, |file| {
                file.declare(Function, ask, "ask");
                let run = member(named(imported(tree("names"), name)), "run");
                file.refer(ReferenceRole::Call, "it.run()", "run", run);
            })
            .graph();
        (name, graph.told("ask.py", "it.run()", "run"))
    });
    let other = || told(&["possible names.py#Other::run()"], &[GapReason::NotStated]);
    assert_eq!(
        told_of,
        [
            ("ByLate", other()),
            ("ByMade", other()),
            ("ByTold", other()),
            ("Alone", told(&[], &[GapReason::NotStated])),
        ]
    );
}

#[test]
fn a_type_taken_of_a_name_is_that_of_the_namespace_before_that_of_the_declaration() {
    use DeclarationKind::{Enum, Module, Type, Variant};
    let text = "enum Tone { Low, High } namespace Tone { type Low; }";
    let graph = Repository::default()
        .file("tone.ts", "tone", text, |file| {
            file.declare(Enum, "enum Tone { Low, High }", "Tone");
            for name in ["Low", "High"] {
                file.declare(Variant, name, name).on_type = true;
            }
            file.declare(Module, "namespace Tone { type Low; }", "Tone");
            file.declare(Type, "type Low;", "Low").module = vec!["Tone".to_owned()];
        })
        .file("ask.ts", "ask", "Low High", |file| {
            for name in ["Low", "High"] {
                let tone = declared(TermKind::ValueOf(imported(tree("tone"), "Tone")));
                file.refer(ReferenceRole::Type, name, name, member(tone, name));
            }
        })
        .graph();
    let led_to = ["Low", "High"].map(|name| {
        let targets = graph.resolution("ask.ts", name, name).targets;
        let kind = |id| {
            let row = graph.reader.declaration(id).unwrap().unwrap();
            row.declaration.kind
        };
        let told = targets.iter();
        told.map(|target| (word(target.confidence), kind(target.symbol)))
            .collect::<Vec<_>>()
    });
    assert_eq!(led_to, [[("proven", Type)], [("proven", Variant)]]);
}

#[test]
fn a_type_that_a_class_is_not_found_to_have_leaves_the_place_open() {
    let panel = "class Panel { }";
    let told_of = |extension: &str, role: ReferenceRole, name: &str, target: Target| {
        let at = format!("ask.{extension}");
        Repository::default()
            .file(&format!("shop.{extension}"), "shop", panel, |file| {
                file.declare(DeclarationKind::Type, panel, "Panel");
            })
            .file(&at, "ask", name, |file| {
                file.refer(role, name, name, target);
            })
            .graph()
            .told(&at, name, name)
    };
    let options = || imported(tree("shop::Panel"), "Options");
    let class = declared(TermKind::ValueOf(imported(tree("shop"), "Panel")));
    let of_class = member(class, "Options");
    let told_of = [
        (
            "the name of the type, taken of the class as a value",
            told_of("ts", ReferenceRole::Type, "Options", of_class),
        ),
        (
            "the name of the type, behind the path of the class",
            told_of(
                "py",
                ReferenceRole::Type,
                "Options",
                Target::Path(options()),
            ),
        ),
        (
            "a member of a value of the type",
            told_of(
                "py",
                ReferenceRole::Call,
                "save",
                member(named(options()), "save"),
            ),
        ),
    ];
    let open = || told(&[], &[GapReason::UnresolvedName]);
    assert_eq!(
        told_of,
        [
            (
                "the name of the type, taken of the class as a value",
                open()
            ),
            ("the name of the type, behind the path of the class", open()),
            ("a member of a value of the type", open()),
        ]
    );
}
