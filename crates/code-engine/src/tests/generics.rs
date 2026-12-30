//! What the parameters of a type stand for in a value of it.

use yw_code_model::facts::{
    Declaration, DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::support::{
    Graph, Repository, Told, calling, declared, giving, member, named, path, result_of,
    stands_under, told, tree, union, with_origin, word,
};

const TYPES: &str = "\
struct Store; impl Store { fn open() { 1 } }
struct Shop; impl Shop { fn open() { 2 } }
trait Opener { fn open() { 3 } }
struct Shelf<T> { item: T1 }
impl Shelf<U> { fn take() { 4 } fn same() { 5 } fn deeper() { 6 } fn run() { self.item.open() } }
struct Pair<A, B> { left: A1, right: B1 }
impl Pair<B, A> { fn last() { 7 } }
struct Crate<T: Opener> { held: T2 }
class Leaf<T> extends Shelf { }
type Shelves<T> = Shelf<Pair<T, Shop>>;
trait Keeper<T> { fn keep() { 8 } }
impl Keeper<V> for Shelf<V> { fn keep() { 9 } fn pick() { 10 } }
impl Shelf<Shop> { fn pick() { 11 } fn peek() { 15 } }
trait Peeker { fn peek() { 16 } }
impl Peeker for Shelf<V> { }
impl Pair<A, A> { fn both() { 17 } }
trait Joint { fn both() { 18 } }
impl Joint for Pair<A, B> { fn both() { 19 } }
impl Shelf<W> { fn wrap() { 20 } fn many() { 21 } fn later() { 22 } fn shadow() { 23 } }
impl Pair<A, B> { fn first() { 24 } }
impl Pair<B, A> { fn second() { 25 } }
type Making<T> = fn() -> T;
trait Up<T> { fn grow() { 26 } }
trait Down<T> { fn grow() { 27 } }
fn make<T>() { 28 }
struct Moved<T> { spare: T3 }
impl Shelf<J> { fn join() { 29 } }
fn one() { 12 }
fn two() { 13 }
fn other() { 14 }
";

fn own(name: &str) -> NamePath {
    leads_to(tree("src::types"), name, NameGround::SameModule)
}

fn of(name: &str) -> Term {
    named(own(name))
}

fn generic(name: &str, arguments: Vec<Term>) -> Term {
    declared(TermKind::Named {
        path: own(name),
        arguments,
    })
}

fn parameter(name: &str, bounds: &[&str]) -> Term {
    declared(TermKind::Parameter {
        name: name.to_owned(),
        bounds: bounds.iter().map(|bound| own(bound)).collect(),
    })
}

fn field(receiver: Term, name: &str) -> Term {
    declared(TermKind::Member {
        receiver: Box::new(receiver),
        name: name.to_owned(),
    })
}

fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|&name| name.to_owned()).collect()
}

/// A block that gives members to a type with these arguments.
fn block<'f>(
    file: &'f mut FactsBuilder,
    start: &str,
    generics: &[&str],
    of: Term,
) -> &'f mut Declaration {
    let piece = line(start);
    let TermKind::Named { path, .. } = &of.kind else {
        panic!("a block is of a declared type");
    };
    let block = file.declare(DeclarationKind::Implementation, piece, &path.written);
    block.generics = names(generics);
    block.target = Some(path.clone());
    block.result = of;
    block
}

fn line(start: &str) -> &str {
    let mut lines = TYPES.lines();
    lines.find(|line| line.starts_with(start)).unwrap()
}

fn declare_types(file: &mut FactsBuilder) {
    use DeclarationKind::{Alias, Field, Function, Implementation, Method, Trait, Type};
    for (name, open) in [("Store", "fn open() { 1 }"), ("Shop", "fn open() { 2 }")] {
        file.declare(Type, &format!("struct {name};"), name);
        let piece = format!("impl {name} {{ {open} }}");
        file.declare(Implementation, &piece, name).target = Some(own(name));
        file.declare(Method, open, "open");
    }
    file.declare(Trait, line("trait Opener"), "Opener");
    file.declare(Method, "fn open() { 3 }", "open");
    file.declare(Type, line("struct Shelf"), "Shelf").generics = names(&["T"]);
    file.declare(Field, "item: T1", "item").result = parameter("T", &[]);
    let shelf = generic("Shelf", vec![parameter("U", &["Opener"])]);
    block(file, "impl Shelf<U>", &["U"], shelf.clone());
    file.declare(Method, "fn take() { 4 }", "take").result = parameter("U", &["Opener"]);
    file.declare(Method, "fn same() { 5 }", "same").result = declared(TermKind::This);
    file.declare(Method, "fn deeper() { 6 }", "deeper").result =
        calling(generic("Shelf", vec![shelf]), "deeper");
    file.declare(Method, "fn run() { self.item.open() }", "run");
    file.refer(
        ReferenceRole::Call,
        "self.item.open()",
        "open",
        member(field(declared(TermKind::This), "item"), "open"),
    );
    file.declare(Type, line("struct Pair"), "Pair").generics = names(&["A", "B"]);
    file.declare(Field, "left: A1", "left").result = parameter("A", &[]);
    file.declare(Field, "right: B1", "right").result = parameter("B", &[]);
    // The block names the parameters of the type the other way round.
    let pair = generic("Pair", vec![parameter("B", &[]), parameter("A", &[])]);
    block(file, "impl Pair", &["A", "B"], pair);
    file.declare(Method, "fn last() { 7 }", "last").result = parameter("A", &[]);
    file.declare(Type, line("struct Crate"), "Crate").generics = names(&["T"]);
    file.declare(Field, "held: T2", "held").result = parameter("T", &["Opener"]);
    let leaf = file.declare(Type, line("class Leaf"), "Leaf");
    leaf.generics = names(&["T"]);
    stands_under(leaf, SupertypeRole::Extends, own("Shelf"));
    let shelves = file.declare(Alias, line("type Shelves"), "Shelves");
    shelves.generics = names(&["T"]);
    let pair = generic("Pair", vec![parameter("T", &[]), of("Shop")]);
    shelves.result = generic("Shelf", vec![pair]);
    file.declare(Trait, line("trait Keeper"), "Keeper").generics = names(&["T"]);
    file.declare(Method, "fn keep() { 8 }", "keep").result = parameter("T", &[]);
    let shelf = generic("Shelf", vec![parameter("V", &[])]);
    block(file, "impl Keeper<V>", &["V"], shelf).contract = Some(own("Keeper"));
    file.declare(Method, "fn keep() { 9 }", "keep").result = parameter("V", &[]);
    file.declare(Method, "fn pick() { 10 }", "pick");
    let shelf = generic("Shelf", vec![of("Shop")]);
    block(file, "impl Shelf<Shop>", &[], shelf);
    file.declare(Method, "fn pick() { 11 }", "pick");
    file.declare(Method, "fn peek() { 15 }", "peek");
    declare_doubles(file);
    declare_makers(file);
    for (piece, name, held) in [
        ("fn one() { 12 }", "one", "Store"),
        ("fn two() { 13 }", "two", "Store"),
        ("fn other() { 14 }", "other", "Shop"),
    ] {
        file.declare(Function, piece, name).result = generic("Shelf", vec![of(held)]);
    }
}

/// What says the same words of different types, or the same member for different arguments.
fn declare_doubles(file: &mut FactsBuilder) {
    use DeclarationKind::{Alias, Method, Trait};
    file.declare(Trait, line("trait Peeker"), "Peeker");
    file.declare(Method, "fn peek() { 16 }", "peek");
    let shelf = |name: &str| generic("Shelf", vec![parameter(name, &[])]);
    let pair =
        |one: &str, other: &str| generic("Pair", vec![parameter(one, &[]), parameter(other, &[])]);
    block(file, "impl Peeker", &["V"], shelf("V")).contract = Some(own("Peeker"));
    block(file, "impl Pair<A, A>", &["A"], pair("A", "A"));
    file.declare(Method, "fn both() { 17 }", "both");
    file.declare(Trait, line("trait Joint"), "Joint");
    file.declare(Method, "fn both() { 18 }", "both");
    block(file, "impl Joint", &["A", "B"], pair("A", "B")).contract = Some(own("Joint"));
    file.declare(Method, "fn both() { 19 }", "both");
    block(file, "impl Shelf<W>", &["W"], shelf("W"));
    file.declare(Method, "fn wrap() { 20 }", "wrap").result = shelf("W");
    file.declare(Method, "fn many() { 21 }", "many").result = list(parameter("W", &[]));
    let later = Box::new(parameter("W", &[]));
    file.declare(Method, "fn later() { 22 }", "later").result =
        declared(TermKind::Function { result: later });
    let shadow = file.declare(Method, "fn shadow() { 23 }", "shadow");
    shadow.generics = names(&["W"]);
    shadow.result = parameter("W", &["Opener"]);
    block(
        file,
        "impl Pair<A, B> { fn first",
        &["A", "B"],
        pair("A", "B"),
    );
    file.declare(Method, "fn first() { 24 }", "first").result = shelf("A");
    block(
        file,
        "impl Pair<B, A> { fn second",
        &["A", "B"],
        pair("B", "A"),
    );
    file.declare(Method, "fn second() { 25 }", "second").result = shelf("A");
    let making = file.declare(Alias, line("type Making"), "Making");
    making.generics = names(&["T"]);
    making.result = declared(TermKind::Function {
        result: Box::new(parameter("T", &[])),
    });
    for (start, name, piece) in [
        ("trait Up", "Up", "fn grow() { 26 }"),
        ("trait Down", "Down", "fn grow() { 27 }"),
    ] {
        file.declare(Trait, line(start), name).generics = names(&["T"]);
        file.declare(Method, piece, "grow").result = calling(both_ways(), "grow");
    }
}

/// What gets its types where it is called.
fn declare_makers(file: &mut FactsBuilder) {
    use DeclarationKind::{Field, Function, Method, Type};
    let make = file.declare(Function, line("fn make"), "make");
    make.generics = names(&["T"]);
    make.result = generic("Shelf", vec![parameter("T", &[])]);
    let moved = file.declare(Type, line("struct Moved"), "Moved");
    moved.generics = names(&["T"]);
    moved.rebound = true;
    file.declare(Field, "spare: T3", "spare").result = parameter("T", &[]);
    let shelf = generic("Shelf", vec![parameter("J", &[])]);
    block(file, "impl Shelf<J>", &["J"], shelf);
    let join = file.declare(Method, "fn join() { 29 }", "join");
    join.generics = names(&["X"]);
    join.result = generic("Pair", vec![parameter("J", &[]), parameter("X", &[])]);
}

fn list(held: Term) -> Term {
    declared(TermKind::Named {
        path: NamePath {
            candidates: Vec::new(),
            written: "List".to_owned(),
        },
        arguments: vec![held],
    })
}

fn element(of: Term) -> Term {
    declared(TermKind::Element(Box::new(of)))
}

/// Something of two types at once, each of them given the object that says so.
fn both_ways() -> Term {
    let given = |name: &str| Box::new(generic(name, vec![declared(TermKind::This)]));
    declared(TermKind::Only {
        term: given("Up"),
        kept: given("Down"),
    })
}

fn world(term: Term, name: &str) -> Graph {
    let text = format!("fn ask(x) {{ x.{name}(); }}");
    Repository::default()
        .file("src/types.rs", "src::types", TYPES, declare_types)
        .file("src/ask.rs", "src::ask", &text, |file| {
            file.declare(DeclarationKind::Function, &text, "ask");
            file.local("x)", "x", term.clone());
            let piece = format!("x.{name}");
            file.refer(ReferenceRole::Call, &piece, name, member(term, name));
        })
        .graph()
}

fn called(term: Term, name: &str) -> Told {
    world(term, name).told("src/ask.rs", &format!("x.{name}"), name)
}

/// The only target, which is not proven where a step to it is not stated.
fn opens(word: &str, name: &str) -> Told {
    let gaps: &[GapReason] = match word {
        "possible" => &[GapReason::NotStated],
        _ => &[],
    };
    told(&[&format!("{word} src/types.rs#{name}::open()")], gaps)
}

#[test]
fn a_parameter_stands_for_the_argument_that_the_value_was_given_for_it() {
    let store = || of("Store");
    let shelf = |held| generic("Shelf", vec![held]);
    let pair = || generic("Pair", vec![of("Store"), of("Shop")]);
    let cases = [
        ("a field", field(shelf(store()), "item"), "Store"),
        ("a method", calling(shelf(store()), "take"), "Store"),
        (
            "one in another",
            field(calling(shelf(shelf(store())), "take"), "item"),
            "Store",
        ),
        ("the second one", field(pair(), "right"), "Shop"),
        (
            "a block with an order of its own",
            calling(pair(), "last"),
            "Shop",
        ),
        (
            "a method that gives its own object",
            field(calling(shelf(store()), "same"), "item"),
            "Store",
        ),
        (
            "another name of a type",
            field(field(generic("Shelves", vec![store()]), "item"), "left"),
            "Store",
        ),
        (
            "a block that fulfils a contract",
            calling(shelf(store()), "keep"),
            "Store",
        ),
        (
            "a static member",
            calling(declared(TermKind::Class(Box::new(shelf(store())))), "take"),
            "Store",
        ),
        (
            "a contract that is the type",
            calling(generic("Keeper", vec![store()]), "keep"),
            "Store",
        ),
    ];
    for (what, term, expected) in cases {
        assert_eq!(called(term, "open"), opens("proven", expected), "{what}");
    }
}

#[test]
fn an_argument_is_as_unsure_as_it_was_given() {
    let guessed = with_origin(Origin::Assumed, of("Store").kind);
    let held = field(generic("Shelf", vec![guessed]), "item");
    assert_eq!(called(held, "open"), opens("possible", "Store"));
    let two = ["Store", "Shop"].map(|held| generic("Shelf", vec![of(held)]));
    assert_eq!(
        called(field(union(two.to_vec()), "item"), "open"),
        told(
            &[
                "possible src/types.rs#Shop::open()",
                "possible src/types.rs#Store::open()"
            ],
            &[GapReason::SeveralTargets]
        )
    );
}

#[test]
fn a_parameter_that_no_argument_is_known_for_has_the_members_of_its_bounds() {
    let store = || of("Store");
    let unknown = || Term::unknown(GapReason::UnknownReceiver, None);
    let nothing = || told(&[], &[GapReason::UnknownReceiver]);
    let cases = [
        ("no arguments", field(of("Shelf"), "item"), nothing()),
        (
            "too few",
            field(generic("Pair", vec![store()]), "right"),
            nothing(),
        ),
        (
            "more than there are parameters",
            field(generic("Shelf", vec![store(), store()]), "item"),
            nothing(),
        ),
        (
            "arguments of the type below, whose parameter has the same name",
            field(generic("Leaf", vec![store()]), "item"),
            nothing(),
        ),
        (
            "a parameter of the method that has the name of one of the type",
            calling(generic("Shelf", vec![store()]), "shadow"),
            opens("possible", "Opener"),
        ),
        (
            "a block of the type above, whose parameter it is",
            calling(generic("Leaf", vec![store()]), "take"),
            opens("possible", "Opener"),
        ),
        (
            "an argument that is not known",
            field(generic("Crate", vec![unknown()]), "held"),
            opens("possible", "Opener"),
        ),
    ];
    for (what, term, expected) in cases {
        assert_eq!(called(term, "open"), expected, "{what}");
    }
    // What a part is given of the type itself counts beside it.
    let first = field(generic("Pair", vec![store()]), "left");
    assert_eq!(called(first, "open"), opens("proven", "Store"));
}

#[test]
fn a_parameter_stands_for_the_argument_that_the_call_writes_for_it() {
    let made = |name: &str, held: &[&str]| {
        let held = held.iter().map(|held| of(held));
        giving(result_of(own(name)), held.collect())
    };
    let joined = || {
        let shelf = generic("Shelf", vec![of("Shop")]);
        giving(calling(shelf, "join"), vec![of("Store")])
    };
    let nothing = || told(&[], &[GapReason::UnknownReceiver]);
    let store = || opens("proven", "Store");
    let cases = [
        ("a class", field(made("Shelf", &["Store"]), "item"), store()),
        (
            "a function",
            field(made("make", &["Store"]), "item"),
            store(),
        ),
        ("a method", field(joined(), "right"), store()),
        (
            "the object of a method",
            field(joined(), "left"),
            opens("proven", "Shop"),
        ),
        (
            "another name of a class",
            field(field(made("Shelves", &["Store"]), "item"), "left"),
            store(),
        ),
        (
            "fewer than there are parameters",
            field(made("Pair", &["Store"]), "right"),
            nothing(),
        ),
        ("none", field(made("make", &[]), "item"), nothing()),
        (
            "a class that may be another one",
            field(made("Moved", &["Store"]), "spare"),
            opens("possible", "Store"),
        ),
    ];
    for (what, term, expected) in cases {
        assert_eq!(called(term, "open"), expected, "{what}");
    }
}

#[test]
fn inside_a_block_the_object_was_given_what_the_block_says() {
    let graph = world(of("Store"), "open");
    assert_eq!(
        graph.told("src/types.rs", "self.item.open()", "open"),
        opens("proven", "Opener")
    );
}

#[test]
fn a_type_is_told_once_whatever_it_was_given() {
    let types = |functions: [&str; 2]| {
        let either = union(functions.map(|name| result_of(own(name))).to_vec());
        let graph = world(either, "take");
        let offset = graph.offset("src/ask.rs", "x)", "x");
        let answer = graph.engine().type_at(&path("src/ask.rs"), offset).unwrap();
        let variants = answer.result.variants.iter();
        variants
            .map(|one| format!("{} {}", word(one.confidence), one.name))
            .collect::<Vec<_>>()
    };
    assert_eq!(types(["one", "two"]), ["proven Shelf"]);
    assert_eq!(types(["one", "other"]), ["proven Shelf"]);
}

#[test]
fn the_same_words_stated_for_two_objects_are_two_types() {
    let two = ["Store", "Shop"];
    let of_both = |name: &str| two.map(|held| calling(generic("Shelf", vec![of(held)]), name));
    let either = |terms: [Term; 2]| union(terms.to_vec());
    let pair = || generic("Pair", vec![of("Store"), of("Shop")]);
    let through = |term: Term| field(field(term, "item"), "left");
    let cases = [
        ("an object", field(either(of_both("wrap")), "item")),
        (
            "what a type of the language holds",
            element(either(of_both("many"))),
        ),
        (
            "one text in two blocks",
            field(
                either([calling(pair(), "first"), calling(pair(), "second")]),
                "item",
            ),
        ),
        (
            "another name with two arguments",
            through(either(two.map(|held| generic("Shelves", vec![of(held)])))),
        ),
    ];
    let both = [
        "possible src/types.rs#Shop::open()",
        "possible src/types.rs#Store::open()",
    ];
    for (what, term) in cases {
        let expected = told(&both, &[GapReason::SeveralTargets]);
        assert_eq!(called(term, "open"), expected, "{what}");
    }
}

#[test]
fn functions_that_give_different_types_are_told_apart() {
    let shelves = ["Store", "Shop"].map(|held| generic("Shelf", vec![of(held)]));
    let later = shelves.map(|shelf| calling(shelf, "later"));
    let making = ["Store", "Shop"].map(|held| generic("Making", vec![of(held)]));
    for functions in [later, making] {
        let graph = world(union(functions.to_vec()), "take");
        let offset = graph.offset("src/ask.rs", "x)", "x");
        let answer = graph.engine().type_at(&path("src/ask.rs"), offset).unwrap();
        let variants = answer.result.variants.iter();
        let sure: Vec<_> = variants.map(|one| word(one.confidence)).collect();
        assert_eq!(sure, ["possible", "possible"]);
    }
}

#[test]
fn a_block_for_one_argument_leaves_open_what_another_block_has() {
    let shelf = |held: Term| generic("Shelf", vec![held]);
    let guessed = with_origin(Origin::Assumed, of("Shop").kind);
    let either = |one: &str, other: &str| {
        let both = [
            format!("possible src/types.rs#{one}()"),
            format!("possible src/types.rs#{other}()"),
        ];
        let both = both.each_ref().map(String::as_str);
        told(&both, &[GapReason::SeveralTargets])
    };
    let pick = || either("<Shelf as Keeper>::pick", "Shelf::pick");
    let peek = || either("Peeker::peek", "Shelf::peek");
    let both = || either("<Pair as Joint>::both", "Pair::both");
    let only = |name: &str| told(&[&format!("proven src/types.rs#{name}()")], &[]);
    let pair = generic("Pair", vec![of("Store"), of("Shop")]);
    let cases = [
        ("another argument", shelf(of("Store")), "pick", pick()),
        (
            "its own argument",
            shelf(of("Shop")),
            "pick",
            only("Shelf::pick"),
        ),
        (
            "an argument that is not sure",
            shelf(guessed),
            "pick",
            pick(),
        ),
        ("no arguments", of("Shelf"), "pick", pick()),
        (
            "arguments of the type below",
            generic("Leaf", vec![of("Shop")]),
            "pick",
            pick(),
        ),
        (
            "a promise of a contract",
            shelf(of("Store")),
            "peek",
            peek(),
        ),
        ("one parameter in two places", pair, "both", both()),
    ];
    // On a value the method of a contract is told beside that of the type, whatever its block is for.
    for (what, term, name, expected) in cases {
        let path = declared(TermKind::Class(Box::new(term)));
        assert_eq!(called(path, name), expected, "{what}");
    }
}

#[test]
fn a_check_takes_a_type_away_with_the_arguments_that_it_names() {
    let left = |name: &str, checked: Term| {
        let value = union(vec![generic(name, vec![of("Store")]), of("Shop")]);
        let term = declared(TermKind::Without {
            term: Box::new(value),
            removed: Box::new(checked),
        });
        let graph = world(term, "take");
        let offset = graph.offset("src/ask.rs", "x)", "x");
        let answer = graph.engine().type_at(&path("src/ask.rs"), offset).unwrap();
        answer.result.variants.len()
    };
    assert_eq!(left("Shelf", of("Shelf")), 1);
    assert_eq!(left("Shelf", generic("Shelf", vec![of("Shop")])), 2);
    // What a type gives to the one it extends is not known.
    assert_eq!(left("Leaf", of("Shelf")), 1);
    assert_eq!(left("Leaf", generic("Shelf", vec![of("Shop")])), 2);
}

#[test]
fn a_type_that_grows_by_its_own_arguments_ends() {
    let grows = calling(generic("Shelf", vec![of("Store")]), "deeper");
    // Each round is of two types at once that are both given the round before.
    let doubles = calling(
        declared(TermKind::Only {
            term: Box::new(generic("Up", vec![of("Store")])),
            kept: Box::new(generic("Down", vec![of("Store")])),
        }),
        "grow",
    );
    for term in [grows, doubles] {
        let (targets, gaps) = called(term, "open");
        assert!(targets.is_empty());
        assert!(!gaps.is_empty());
    }
}

#[test]
fn a_parameter_is_the_same_one_only_inside_the_question() {
    let text = "fn ask<T: Opener>(x) { x.item.open(); }";
    let held = generic("Shelf", vec![parameter("T", &["Opener"])]);
    let deep = element(element(element(list(list(list(held))))));
    let again = result_of(leads_to(tree("src::ask"), "ask", NameGround::SameModule));
    let ask = |term: Term| {
        let graph = Repository::default()
            .file("src/types.rs", "src::types", TYPES, declare_types)
            .file("src/ask.rs", "src::ask", text, |file| {
                let ask = file.declare(DeclarationKind::Function, text, "ask");
                ask.generics = names(&["T"]);
                ask.result = generic("Shelf", vec![parameter("T", &["Opener"])]);
                let receiver = member(field(term, "item"), "open");
                file.refer(ReferenceRole::Call, "x.item.open()", "open", receiver);
            })
            .graph();
        graph.told("src/ask.rs", "x.item.open()", "open")
    };
    assert_eq!(ask(deep.clone()), opens("proven", "Opener"));
    assert_eq!(ask(union(vec![deep, again])), opens("possible", "Opener"));
}
