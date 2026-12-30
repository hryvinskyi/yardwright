//! Which member a name is, by the type it is taken of.

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::support::{
    Graph, Repository, Told, calling, declared, imported, member, named, namespace, null,
    result_of, stands_under, told, tree, union, with_origin,
};

const ZOO: &str = "\
class Store { fn open() { 1 } fn same() { 2 } fn find() { 3 } size: Shop; open: int; }
class Shop { fn open() { 4 } fn close() { 5 } }
class Loud extends Store { fn open() { 6 } }
class Leaf extends Store { fn leaf() { 7 } }
mix Bell { fn ring() { 8 } fn close() { 9 } }
class Tower extends Shop { use Bell; }
interface Finder { fn find() { 10 } fn seek() { 11 } }
class Shelf implements Finder { fn find() { 12 } }
class Foreign extends Gone implements Finder { fn own() { 13 } }
class Both extends Shop, Store { fn both() { 14 } }
class Round extends Round { fn turn() { 15 } }
class Magic { fn magic() { 16 } fn __call() { 17 } }
enum Shape { Circle }
impl Store { fn extra() { 18 } }
impl Finder for Store { fn seek() { 19 } fn extra() { 20 } }
impl Finder for Shop { fn seek() { 21 } }
type Depot = Store;
type Ring = Ring;
fn make() { 22 }
fn guess() { 23 }
fn anything() { 24 }
";

/// A name that the file of the zoo declares.
fn zoo(name: &str) -> NamePath {
    leads_to(namespace("Zoo"), name, NameGround::SameModule)
}

fn of(name: &str) -> Term {
    named(zoo(name))
}

fn piece(start: &str) -> &'static str {
    ZOO.lines().find(|line| line.starts_with(start)).unwrap()
}

fn method(file: &mut FactsBuilder, body: u8, name: &str, result: Term) {
    file.declare(
        DeclarationKind::Method,
        &format!("fn {name}() {{ {body} }}"),
        name,
    )
    .result = result;
}

fn declare_zoo(file: &mut FactsBuilder) {
    use DeclarationKind::{Alias, Enum, Field, Function, Implementation, Interface, Trait, Type};
    use SupertypeRole::{Extends, Implements, Mixes};
    let int = || declared(TermKind::Builtin("int".to_owned()));

    file.declare(Type, piece("class Store"), "Store");
    method(file, 1, "open", int());
    method(file, 2, "same", declared(TermKind::This));
    method(file, 3, "find", union(vec![of("Store"), null()]));
    file.declare(Field, "size: Shop;", "size").result = of("Shop");
    file.declare(Field, "open: int;", "open").result = int();
    file.declare(Type, piece("class Shop"), "Shop");
    method(file, 4, "open", int());
    method(file, 5, "close", int());
    let loud = file.declare(Type, piece("class Loud"), "Loud");
    stands_under(loud, Extends, zoo("Store"));
    method(file, 6, "open", int());
    let leaf = file.declare(Type, piece("class Leaf"), "Leaf");
    stands_under(leaf, Extends, zoo("Store"));
    method(file, 7, "leaf", declared(TermKind::Parent));
    file.declare(Trait, piece("mix Bell"), "Bell");
    method(file, 8, "ring", int());
    method(file, 9, "close", int());
    let tower = file.declare(Type, piece("class Tower"), "Tower");
    stands_under(tower, Extends, zoo("Shop"));
    stands_under(tower, Mixes, zoo("Bell"));
    file.declare(Interface, piece("interface Finder"), "Finder");
    method(file, 10, "find", union(vec![of("Store"), null()]));
    method(file, 11, "seek", int());
    let shelf = file.declare(Type, piece("class Shelf"), "Shelf");
    stands_under(shelf, Implements, zoo("Finder"));
    method(file, 12, "find", of("Store"));
    let foreign = file.declare(Type, piece("class Foreign"), "Foreign");
    stands_under(foreign, Extends, imported(namespace("Far"), "Gone"));
    stands_under(foreign, Implements, zoo("Finder"));
    method(file, 13, "own", int());
    let both = file.declare(Type, piece("class Both"), "Both");
    stands_under(both, Extends, zoo("Shop"));
    stands_under(both, Extends, zoo("Store"));
    method(file, 14, "both", int());
    let round = file.declare(Type, piece("class Round"), "Round");
    stands_under(round, Extends, zoo("Round"));
    method(file, 15, "turn", int());
    file.declare(Type, piece("class Magic"), "Magic");
    method(file, 16, "magic", int());
    method(file, 17, "__call", int());
    file.gap(GapReason::DynamicRegistration, "fn __call() { 17 }");
    file.declare(Enum, piece("enum Shape"), "Shape");
    file.declare(DeclarationKind::Variant, "Circle", "Circle");
    file.declare(Implementation, piece("impl Store"), "Store")
        .target = Some(zoo("Store"));
    method(file, 18, "extra", int());
    let finds = file.declare(Implementation, piece("impl Finder for Store"), "Store");
    finds.target = Some(zoo("Store"));
    finds.contract = Some(zoo("Finder"));
    method(file, 19, "seek", int());
    method(file, 20, "extra", int());
    let shops = file.declare(Implementation, piece("impl Finder for Shop"), "Shop");
    shops.target = Some(zoo("Shop"));
    shops.contract = Some(zoo("Finder"));
    method(file, 21, "seek", int());
    file.declare(Alias, piece("type Depot"), "Depot").result = of("Store");
    file.declare(Alias, piece("type Ring"), "Ring").result = of("Ring");
    file.declare(Function, "fn make() { 22 }", "make").result = of("Store");
    file.declare(Function, "fn guess() { 23 }", "guess").result =
        with_origin(Origin::Inferred, of("Store").kind);
    file.declare(Function, "fn anything() { 24 }", "anything");
}

/// The zoo with a function in another file that uses a member of a value of this type.
fn used(role: ReferenceRole, receiver: Term, name: &str) -> Graph {
    let text = format!("fn ask() {{ {name} }}");
    Repository::default()
        .file("zoo.php", "Zoo", ZOO, declare_zoo)
        .file("ask.php", "Zoo", &text, |file| {
            file.declare(DeclarationKind::Function, &text, "ask");
            file.refer(role, &format!("{{ {name} }}"), name, member(receiver, name));
        })
        .graph()
}

fn called(receiver: Term, name: &str) -> Told {
    used(ReferenceRole::Call, receiver, name).told("ask.php", &format!("{{ {name} }}"), name)
}

fn proven(target: &str) -> Told {
    told(&[&format!("proven zoo.php#{target}")], &[])
}

fn possible(targets: &[&str], gaps: &[GapReason]) -> Told {
    let targets: Vec<String> = targets
        .iter()
        .map(|target| format!("possible zoo.php#{target}"))
        .collect();
    (targets, gaps.to_vec())
}

fn unknown(reason: GapReason) -> Told {
    told(&[], &[reason])
}

#[test]
fn the_nearest_member_wins_the_types_own_first_and_the_contracts_last() {
    for (receiver, name, expected) in [
        ("Store", "open", proven("Store::open()")),
        ("Store", "extra", proven("Store::extra()")),
        ("Store", "seek", proven("<Store as Finder>::seek()")),
        ("Loud", "open", proven("Loud::open()")),
        ("Leaf", "open", proven("Store::open()")),
        ("Leaf", "extra", proven("Store::extra()")),
        ("Tower", "close", proven("Bell::close()")),
        ("Tower", "open", proven("Shop::open()")),
        ("Shelf", "seek", proven("Finder::seek()")),
        ("Shop", "find", proven("Finder::find()")),
        ("Finder", "find", proven("Finder::find()")),
        ("Depot", "open", proven("Store::open()")),
        ("Store", "nothing", unknown(GapReason::MemberNotHere)),
        ("Round", "nothing", unknown(GapReason::MemberNotHere)),
        ("Magic", "nothing", unknown(GapReason::DynamicRegistration)),
        ("Ring", "open", unknown(GapReason::TypeCycle)),
    ] {
        assert_eq!(called(of(receiver), name), expected, "{receiver} {name}");
    }
}

#[test]
fn a_base_that_is_not_here_may_have_the_member_that_only_a_contract_shows() {
    assert_eq!(called(of("Foreign"), "own"), proven("Foreign::own()"));
    assert_eq!(
        called(of("Foreign"), "find"),
        possible(&["Finder::find()"], &[GapReason::UnresolvedName])
    );
}

#[test]
fn two_bases_that_both_have_the_member_are_both_told() {
    assert_eq!(
        called(of("Both"), "open"),
        possible(
            &["Shop::open()", "Store::open()"],
            &[GapReason::SeveralTargets]
        )
    );
    assert_eq!(called(of("Both"), "same"), proven("Store::same()"));
}

#[test]
fn a_field_and_a_method_of_one_name_never_answer_for_each_other() {
    let field = |receiver: &str, name: &str| {
        used(ReferenceRole::Field, of(receiver), name).told(
            "ask.php",
            &format!("{{ {name} }}"),
            name,
        )
    };
    assert_eq!(field("Store", "open"), proven("Store::open"));
    assert_eq!(field("Shop", "open"), unknown(GapReason::MemberNotHere));
    assert_eq!(
        called(of("Store"), "size"),
        unknown(GapReason::MemberNotHere)
    );
}

#[test]
fn a_member_read_as_a_value_is_a_method_where_no_field_has_the_name() {
    let graph = used(ReferenceRole::Value, of("Shop"), "close");
    assert_eq!(
        graph.told("ask.php", "{ close }", "close"),
        proven("Shop::close()")
    );
}

#[test]
fn every_type_the_receiver_may_have_gives_a_target_and_the_absence_of_a_value_gives_none() {
    let both = &["Shop::open()", "Store::open()"];
    let missing = Term::unknown(GapReason::UnknownReceiver, None);
    for (receiver, expected) in [
        (vec![of("Store"), null()], proven("Store::open()")),
        (
            vec![of("Store"), of("Shop")],
            possible(both, &[GapReason::SeveralTargets]),
        ),
        (vec![of("Store"), of("Leaf")], proven("Store::open()")),
        (
            vec![of("Store"), missing],
            possible(&["Store::open()"], &[GapReason::UnknownReceiver]),
        ),
        (vec![null()], unknown(GapReason::UnresolvedName)),
    ] {
        let words = format!("{receiver:?}");
        assert_eq!(called(union(receiver), "open"), expected, "{words}");
    }
}

#[test]
fn a_call_gives_the_declared_result_and_an_inferred_or_assumed_one_proves_nothing() {
    let store = || proven("Store::open()");
    let unsure = || possible(&["Store::open()"], &[GapReason::NotStated]);
    for (receiver, expected) in [
        (result_of(zoo("make")), store()),
        (result_of(zoo("Store")), store()),
        (result_of(zoo("guess")), unsure()),
        (calling(of("Store"), "find"), store()),
        (calling(of("Finder"), "find"), store()),
        (with_origin(Origin::Assumed, of("Store").kind), unsure()),
        (
            with_origin(Origin::Assumed, result_of(zoo("make")).kind),
            unsure(),
        ),
        (
            result_of(zoo("anything")),
            unknown(GapReason::UnresolvedName),
        ),
    ] {
        let words = format!("{receiver:?}");
        assert_eq!(called(receiver, "open"), expected, "{words}");
    }
}

#[test]
fn a_method_that_gives_its_own_object_gives_the_type_it_was_called_on() {
    let own_of = |name: &str| calling(of(name), "same");
    assert_eq!(called(own_of("Loud"), "open"), proven("Loud::open()"));
    assert_eq!(
        called(calling(own_of("Leaf"), "same"), "leaf"),
        proven("Leaf::leaf()")
    );
    let made = calling(declared(TermKind::Class(Box::new(of("Loud")))), "same");
    assert_eq!(called(made, "open"), proven("Loud::open()"));
}

#[test]
fn the_parent_is_that_of_the_type_that_declares_the_running_member() {
    assert_eq!(
        called(calling(of("Leaf"), "leaf"), "open"),
        proven("Store::open()")
    );
}

#[test]
fn a_field_and_a_value_of_an_enumeration_have_their_types() {
    let size = declared(TermKind::Member {
        receiver: Box::new(of("Store")),
        name: "size".to_owned(),
    });
    assert_eq!(called(size, "close"), proven("Shop::close()"));
}

#[test]
fn the_steps_of_a_call_say_where_each_type_and_each_member_is_stated() {
    let receiver = calling(of("Leaf"), "find");
    let graph = used(ReferenceRole::Call, receiver, "open");
    let resolution = graph.resolution("ask.php", "{ open }", "open");
    let steps = super::support::steps_of(&resolution);
    let told: Vec<(StepKind, String)> = steps
        .iter()
        .map(|step| {
            let to = step.address.as_ref().map(|to| to.qualified.clone());
            (step.what, to.unwrap_or_default())
        })
        .collect();
    let expected = [
        (StepKind::Type, "Leaf"),
        (StepKind::SameModule, "Leaf"),
        (StepKind::Supertype, "Store"),
        (StepKind::SameModule, "Store"),
        (StepKind::Member, "Store::find"),
        (StepKind::Result, "Store::find"),
        (StepKind::Type, "Store"),
        (StepKind::SameModule, "Store"),
        (StepKind::Member, "Store::open"),
    ];
    assert_eq!(told, expected.map(|(what, to)| (what, to.to_owned())));
    let last = &steps[steps.len() - 1];
    assert_eq!(
        (last.path.as_str(), last.site.span.start),
        ("ask.php", graph.offset("ask.php", "{ open }", "open"))
    );
    assert!(resolution.gaps.is_empty());
}

#[test]
fn a_name_that_is_computed_claims_nothing() {
    let graph = Repository::default()
        .file("a.php", "Zoo", "$x->$name()", |file| {
            file.refer(ReferenceRole::Call, "$name", "$name", Target::Dynamic);
        })
        .graph();
    assert_eq!(
        graph.told("a.php", "$name", "$name"),
        unknown(GapReason::DynamicName)
    );
}

#[test]
fn a_variant_is_named_as_a_type_is_and_its_fields_are_taken_of_it() {
    let text = "enum Kind { Open { size, more: u8 }, Shut { size: u8 } }";
    let ask = "fn ask() { Open Open.size Shut.size Shut.more any.more }";
    let kind = |name: &str| imported(tree("src::kind"), name);
    let class = || declared(TermKind::Class(Box::new(named(kind("Kind")))));
    let of = |variant: &str| {
        declared(TermKind::Member {
            receiver: Box::new(class()),
            name: variant.to_owned(),
        })
    };
    let graph = Repository::default()
        .file("src/kind.rs", "src::kind", text, |file| {
            use DeclarationKind::{Enum, Field, Variant};
            file.declare(Enum, text, "Kind");
            file.declare(Variant, "Open { size, more: u8 }", "Open");
            file.declare(Field, "size, ", "size");
            file.declare(Field, "more: u8", "more");
            file.declare(Variant, "Shut { size: u8 }", "Shut");
            file.declare(Field, "size: u8", "size");
        })
        .file("src/ask.rs", "src::ask", ask, |file| {
            use ReferenceRole::{Field, Type};
            file.refer(Type, "{ Open", "Open", member(class(), "Open"));
            file.refer(Field, "Open.size", "size", member(of("Open"), "size"));
            file.refer(Field, "Shut.size", "size", member(of("Shut"), "size"));
            file.refer(Field, "Shut.more", "more", member(of("Shut"), "more"));
            file.refer(
                Field,
                "any.more",
                "more",
                member(named(kind("Kind")), "more"),
            );
        })
        .graph();
    for (piece, name, expected) in [
        ("{ Open", "Open", Some("Open")),
        ("Open.size", "size", Some("Open::size")),
        ("Shut.size", "size", Some("Shut::size")),
        ("Shut.more", "more", None),
        // It is not said of which variant the value is.
        ("any.more", "more", None),
    ] {
        let expected = expected.map_or(unknown(GapReason::UnresolvedName), |target| {
            told(&[&format!("proven src/kind.rs#Kind::{target}")], &[])
        });
        assert_eq!(graph.told("src/ask.rs", piece, name), expected, "{piece}");
    }
}
