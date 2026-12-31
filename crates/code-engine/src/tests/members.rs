//! Which member a name is, by the type it is taken of.

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole, Target, Visibility,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;
use yw_code_model::packages::{Reach, ReachedNames, SourceRoot};
use yw_code_model::terms::{Origin, Term, TermKind};

use super::support::{
    Graph, Repository, Told, a_dependency, a_package, a_root, calling, declared, imported, member,
    named, namespace, null, result_of, stands_under, told, tree, union, with_origin,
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

const REVIEW: &str = "\
struct Shelf;
impl Shelf { fn count() { 1 } }
struct Review { prs: Shelf }
impl Review { const LIMIT; fn prs() { 2 } }
fn ask() { map(Review::prs) Review::LIMIT one.prs.count() }";

#[test]
fn a_name_behind_the_path_of_a_type_of_rust_is_never_a_field() {
    use DeclarationKind::{Constant, Field, Function, Implementation, Method, Type};
    let own = |name: &str| leads_to(tree("src::review"), name, NameGround::SameFile);
    let review = || named(own("Review"));
    let graph = Repository::default()
        .file("src/review.rs", "src::review", REVIEW, |file| {
            let line = |start: &str| {
                let mut lines = REVIEW.lines();
                lines.find(|line| line.starts_with(start)).unwrap()
            };
            file.declare(Type, "struct Shelf;", "Shelf");
            file.declare(Implementation, line("impl Shelf"), "Shelf")
                .target = Some(own("Shelf"));
            file.declare(Method, "fn count() { 1 }", "count");
            file.declare(Type, line("struct Review"), "Review");
            file.declare(Field, "prs: Shelf", "prs").result = named(own("Shelf"));
            file.declare(Implementation, line("impl Review"), "Review")
                .target = Some(own("Review"));
            file.declare(Constant, "const LIMIT;", "LIMIT");
            file.declare(Method, "fn prs() { 2 }", "prs");
            file.declare(Function, line("fn ask"), "ask");
            for (piece, name) in [("Review::prs", "prs"), ("Review::LIMIT", "LIMIT")] {
                let class = declared(TermKind::Class(Box::new(review())));
                file.refer(ReferenceRole::Value, piece, name, member(class, name));
            }
            let read = declared(TermKind::Member {
                receiver: Box::new(review()),
                name: "prs".to_owned(),
            });
            let count = member(read, "count");
            file.refer(ReferenceRole::Call, "one.prs.count()", "count", count);
        })
        .graph();
    let told_of = [
        ("Review::prs", "prs"),
        ("Review::LIMIT", "LIMIT"),
        ("one.prs.count()", "count"),
    ]
    .map(|(piece, name)| (piece, graph.told("src/review.rs", piece, name)));
    let proven = |target: &str| told(&[&format!("proven src/review.rs#{target}")], &[]);
    assert_eq!(
        told_of,
        [
            ("Review::prs", proven("Review::prs()")),
            ("Review::LIMIT", proven("Review::LIMIT")),
            // What an object has under the name is the field.
            ("one.prs.count()", proven("Shelf::count()")),
        ]
    );
}

#[test]
fn a_name_behind_a_class_of_php_may_be_a_field_of_the_class() {
    let class = declared(TermKind::Class(Box::new(of("Store"))));
    let size = declared(TermKind::Member {
        receiver: Box::new(class),
        name: "size".to_owned(),
    });
    assert_eq!(called(size, "close"), proven("Shop::close()"));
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

const SHED: &str = "\
struct Shed;
impl Shed { fn lock() { 1 } fn count() { 2 } fn push() { 3 } fn wave() { 4 } }
mod inner { impl Shed { fn deep() { 5 } } }
";

const LOCK: &str = "\
trait Lock { fn lock(); fn push(); fn wave() { 6 } }
impl Lock for Shed { fn lock() { 7 } fn push() { 8 } }
";

/// The module of the shed when a manifest names its file as a program, which declares this module and
/// that of the lock. The files of both stand beside it, and both name the shed by the directory.
const OF_THE_PROGRAM: &str = "src::cfg";

/// Where a member leads that code of a module takes of a shed. `lock`, `count` and `deep` are
/// private, and a trait of another module has a `lock`, a `push` and a `wave` for the shed too.
fn of_a_shed(module: &str, receiver: Term, name: &str) -> Told {
    use DeclarationKind::{Implementation, Method, Module, Trait, Type};
    let is_program = module == OF_THE_PROGRAM;
    let shed = || imported(tree("src::shed"), "Shed");
    let beside = || imported(tree(if is_program { "src" } else { "src::shed" }), "Shed");
    let ask = format!("fn ask() {{ it.{name}() }}");
    let piece = format!("it.{name}()");
    let used = |file: &mut FactsBuilder| {
        file.declare(DeclarationKind::Function, &ask, "ask");
        let taken = member(receiver.clone(), name);
        file.refer(ReferenceRole::Call, &piece, name, taken);
    };
    let is_beside = module == "src::shed";
    let (at, own, apart) = if is_beside {
        ("src/shed.rs", "src/ask.rs", "src::apart")
    } else if is_program {
        ("src/cfg.rs", "src/cfg.rs", module)
    } else {
        ("src/ask.rs", "src/ask.rs", module)
    };
    let mut repository = Repository::default();
    if is_program {
        let mut package = a_package("own", Ecosystem::cargo(), "");
        let program = SourceRoot {
            each_file_alone: true,
            reach: Reach {
                names: ReachedNames::Itself,
                own_only: false,
            },
            ..a_root("src/shed", "")
        };
        package.roots = vec![a_root("src", "own"), program];
        repository = repository.package(package);
    }
    repository
        .file(
            "src/shed.rs",
            "src::shed",
            &format!("{SHED}{ask}"),
            |file| {
                let line = |start: &str| SHED.lines().find(|line| line.starts_with(start)).unwrap();
                file.declare(Type, "struct Shed;", "Shed");
                file.declare(Implementation, line("impl Shed"), "Shed")
                    .target = Some(shed());
                for (body, name, visibility) in [
                    (1, "lock", Visibility::Private),
                    (2, "count", Visibility::Private),
                    (3, "push", Visibility::Public),
                    (4, "wave", Visibility::Public),
                ] {
                    let piece = format!("fn {name}() {{ {body} }}");
                    file.declare(Method, &piece, name).visibility = visibility;
                }
                file.declare(Module, line("mod inner"), "inner");
                let block = file.declare(Implementation, "impl Shed { fn deep() { 5 } }", "Shed");
                block.target = Some(shed());
                block.module = vec!["inner".to_owned()];
                let deep = file.declare(Method, "fn deep() { 5 }", "deep");
                deep.visibility = Visibility::Private;
                deep.module = vec!["inner".to_owned()];
                if is_program {
                    for child in ["src::shed::cfg", "src::shed::lock"] {
                        file.child(tree(child), Vec::new());
                    }
                }
                if is_beside {
                    used(file);
                }
            },
        )
        .file("src/lock.rs", "src::lock", LOCK, |file| {
            let line = |start: &str| LOCK.lines().find(|line| line.starts_with(start)).unwrap();
            file.declare(Trait, line("trait Lock"), "Lock");
            file.declare(Method, "fn lock();", "lock");
            file.declare(Method, "fn push();", "push");
            file.declare(Method, "fn wave() { 6 }", "wave");
            let block = file.declare(Implementation, line("impl Lock"), "Shed");
            block.target = Some(beside());
            block.contract = Some(leads_to(tree("src::lock"), "Lock", NameGround::SameModule));
            file.declare(Method, "fn lock() { 7 }", "lock");
            file.declare(Method, "fn push() { 8 }", "push");
        })
        .file(own, apart, &ask, |file| {
            if !is_beside {
                used(file);
            }
        })
        .graph()
        .told(at, &piece, name)
}

#[test]
fn a_private_member_is_passed_over_where_its_module_does_not_reach() {
    let shed = || named(imported(tree("src::shed"), "Shed"));
    let told_of = [
        ("src::ask", "lock"),
        ("src::ask", "count"),
        ("src::shed", "count"),
        ("src::shed::below", "count"),
        ("src::shed", "deep"),
    ]
    .map(|(module, name)| (module, name, of_a_shed(module, shed(), name)));
    let of_the_program = named(imported(tree("src"), "Shed"));
    let proven = |target: &str| told(&[&format!("proven src/{target}")], &[]);
    // Nothing else has it, so that the code is broken or not all of it is seen.
    let perhaps = |target: &str| {
        let target = format!("possible src/{target}");
        told(&[&target], &[GapReason::NotStated])
    };
    assert_eq!(
        told_of,
        [
            ("src::ask", "lock", proven("lock.rs#<Shed as Lock>::lock()")),
            ("src::ask", "count", perhaps("shed.rs#Shed::count()")),
            ("src::shed", "count", proven("shed.rs#Shed::count()")),
            ("src::shed::below", "count", proven("shed.rs#Shed::count()")),
            ("src::shed", "deep", perhaps("shed.rs#inner::Shed::deep()")),
        ]
    );
    // A module that the program declares is below it, wherever its file stands.
    assert_eq!(
        of_a_shed(OF_THE_PROGRAM, of_the_program, "count"),
        proven("shed.rs#Shed::count()")
    );
}

/// The text does not tell how a method takes its object, and one that takes it as a value comes
/// before one that takes it by reference.
#[test]
fn a_method_of_a_value_may_be_that_of_a_trait_where_the_type_has_one_of_the_name() {
    let shed = || named(imported(tree("src::shed"), "Shed"));
    let class = || declared(TermKind::Class(Box::new(shed())));
    let of_the_program = named(imported(tree("src"), "Shed"));
    let told_of = [
        ("src::ask", "push", shed()),
        ("src::ask", "wave", shed()),
        ("src::ask", "push", class()),
        (OF_THE_PROGRAM, "lock", of_the_program),
    ]
    .map(|(module, name, receiver)| of_a_shed(module, receiver, name));
    let either = |of_trait: &str, own: &str| {
        let (of_trait, own) = (format!("possible {of_trait}"), format!("possible {own}"));
        told(&[&of_trait, &own], &[GapReason::SeveralTargets])
    };
    assert_eq!(
        told_of,
        [
            either(
                "src/lock.rs#<Shed as Lock>::push()",
                "src/shed.rs#Shed::push()"
            ),
            either("src/lock.rs#Lock::wave()", "src/shed.rs#Shed::wave()"),
            // A path through the type means what the type has itself.
            told(&["proven src/shed.rs#Shed::push()"], &[]),
            // The place may name the private one of the type.
            either(
                "src/lock.rs#<Shed as Lock>::lock()",
                "src/shed.rs#Shed::lock()"
            ),
        ]
    );
}

const BOX: &str = "\
class Box { fn hide() { 1 } fn keep() { 2 } fn __call() { 3 } fn own() { this.hide() } }
class Small extends Box { fn below() { this.hide() this.keep() } }
trait Loud { fn shout() { 4 } }
class Horn { use Loud; fn blow() { this.shout() } }
fn ask() { it.hide() it.keep() }
";

#[test]
fn a_class_that_answers_for_any_name_does_so_for_a_member_that_the_place_may_not_name() {
    use DeclarationKind::{Function, Method, Trait, Type};
    let graph = Repository::default()
        .file("box.php", "Zoo", BOX, |file| {
            let line = |start: &str| BOX.lines().find(|line| line.starts_with(start)).unwrap();
            file.declare(Type, line("class Box"), "Box");
            file.declare(Method, "fn hide() { 1 }", "hide").visibility = Visibility::Private;
            file.declare(Method, "fn keep() { 2 }", "keep").visibility = Visibility::Package;
            file.declare(Method, "fn __call() { 3 }", "__call");
            file.gap(GapReason::DynamicRegistration, "fn __call() { 3 }");
            file.declare(Method, "fn own() { this.hide() }", "own");
            let small = file.declare(Type, line("class Small"), "Small");
            stands_under(small, SupertypeRole::Extends, zoo("Box"));
            let below = "fn below() { this.hide() this.keep() }";
            file.declare(Method, below, "below");
            file.declare(Trait, line("trait Loud"), "Loud");
            file.declare(Method, "fn shout() { 4 }", "shout").visibility = Visibility::Private;
            let horn = file.declare(Type, line("class Horn"), "Horn");
            stands_under(horn, SupertypeRole::Mixes, zoo("Loud"));
            file.declare(Method, "fn blow() { this.shout() }", "blow");
            file.declare(Function, line("fn ask"), "ask");
            for (piece, name, of_type) in [
                ("own() { this.hide()", "hide", "Box"),
                ("below() { this.hide()", "hide", "Small"),
                ("this.keep()", "keep", "Small"),
                ("this.shout()", "shout", "Horn"),
                ("it.hide()", "hide", "Box"),
                ("it.keep()", "keep", "Box"),
            ] {
                file.refer(ReferenceRole::Call, piece, name, member(of(of_type), name));
            }
        })
        .graph();
    let told_of = [
        ("own() { this.hide()", "hide"),
        ("below() { this.hide()", "hide"),
        ("this.keep()", "keep"),
        ("this.shout()", "shout"),
        ("it.hide()", "hide"),
        ("it.keep()", "keep"),
    ]
    .map(|(piece, name)| (piece, graph.told("box.php", piece, name)));
    let proven = |target: &str| told(&[&format!("proven box.php#{target}")], &[]);
    let answered = || unknown(GapReason::DynamicRegistration);
    assert_eq!(
        told_of,
        [
            ("own() { this.hide()", proven("Box::hide()")),
            ("below() { this.hide()", answered()),
            ("this.keep()", proven("Box::keep()")),
            // A trait gives its members to the class as the class's own.
            ("this.shout()", proven("Loud::shout()")),
            ("it.hide()", answered()),
            ("it.keep()", answered()),
        ]
    );
}

const KIN: &str = "\
class Kin { fn foo() { 1 } size: one; fn made() { 2 } LIMIT: one; fn shout() { 3 } word: one; \
fn hide() { 4 } fn ask_kin() { kin.hide() Kin.hide() } fn __construct() { 10 } }
mix Loud { fn shout() { 5 } }
class Near extends Kin { use Loud; fn foo() { 6 } size: two; fn made() { 7 } LIMIT: two; \
fn word() { 8 } fn hide() { 9 } fn __construct() { 11 } }
class Side extends Kin { fn ask() { it.foo() it.size Near.made() it.shout() Near.LIMIT it.word() \
it.hide() it.__construct() } }
mix Shy { fn dig() { 12 } }
class Den { use Shy; fn dig() { 13 } fn ask_den() { den.dig() } }
class Burrow extends Den { fn dig() { 14 } }
";

#[test]
fn a_protected_member_is_that_of_the_nearest_class_wherever_it_was_declared_first() {
    use DeclarationKind::{Constant, Field, Method, Trait, Type};
    use ReferenceRole::{Call, Field as Read, Value};
    let class = || declared(TermKind::Class(Box::new(of("Near"))));
    let asked = [
        (Call, "it.foo()", "foo", of("Near")),
        (Read, "it.size", "size", of("Near")),
        (Call, "Near.made()", "made", class()),
        (Call, "it.shout()", "shout", of("Near")),
        (Value, "Near.LIMIT", "LIMIT", class()),
        (Call, "it.word()", "word", of("Near")),
        (Call, "it.hide()", "hide", of("Near")),
        (Call, "it.__construct()", "__construct", of("Near")),
        (Call, "kin.hide()", "hide", of("Near")),
        (Call, "Kin.hide()", "hide", class()),
        (Call, "den.dig()", "dig", of("Burrow")),
    ];
    let graph = Repository::default()
        .file("kin.php", "Zoo", KIN, |file| {
            let line = |start: &str| KIN.lines().find(|line| line.starts_with(start)).unwrap();
            let kept = |file: &mut FactsBuilder, kind, piece: &str, name: &str| {
                file.declare(kind, piece, name).visibility = Visibility::Package;
            };
            file.declare(Type, line("class Kin"), "Kin");
            kept(file, Method, "fn foo() { 1 }", "foo");
            kept(file, Field, "size: one;", "size");
            kept(file, Method, "fn made() { 2 }", "made");
            kept(file, Constant, "LIMIT: one;", "LIMIT");
            kept(file, Method, "fn shout() { 3 }", "shout");
            kept(file, Field, "word: one;", "word");
            file.declare(Method, "fn hide() { 4 }", "hide").visibility = Visibility::Private;
            let ask = "fn ask_kin() { kin.hide() Kin.hide() }";
            file.declare(Method, ask, "ask_kin");
            kept(file, Method, "fn __construct() { 10 }", "__construct");
            file.declare(Trait, line("mix Loud"), "Loud");
            kept(file, Method, "fn shout() { 5 }", "shout");
            let near = file.declare(Type, line("class Near"), "Near");
            stands_under(near, SupertypeRole::Extends, zoo("Kin"));
            stands_under(near, SupertypeRole::Mixes, zoo("Loud"));
            kept(file, Method, "fn foo() { 6 }", "foo");
            kept(file, Field, "size: two;", "size");
            kept(file, Method, "fn made() { 7 }", "made");
            kept(file, Constant, "LIMIT: two;", "LIMIT");
            kept(file, Method, "fn word() { 8 }", "word");
            kept(file, Method, "fn hide() { 9 }", "hide");
            kept(file, Method, "fn __construct() { 11 }", "__construct");
            let side = file.declare(Type, line("class Side"), "Side");
            stands_under(side, SupertypeRole::Extends, zoo("Kin"));
            let ask = line("class Side").trim_start_matches("class Side extends Kin { ");
            file.declare(Method, ask.strip_suffix(" }").unwrap(), "ask");
            file.declare(Trait, line("mix Shy"), "Shy");
            file.declare(Method, "fn dig() { 12 }", "dig").visibility = Visibility::Private;
            let den = file.declare(Type, line("class Den"), "Den");
            stands_under(den, SupertypeRole::Mixes, zoo("Shy"));
            file.declare(Method, "fn dig() { 13 }", "dig");
            file.declare(Method, "fn ask_den() { den.dig() }", "ask_den");
            let burrow = file.declare(Type, line("class Burrow"), "Burrow");
            stands_under(burrow, SupertypeRole::Extends, zoo("Den"));
            file.declare(Method, "fn dig() { 14 }", "dig");
            for (role, piece, name, receiver) in &asked {
                file.refer(*role, piece, name, member(receiver.clone(), name));
            }
        })
        .graph();
    let told_of = asked
        .each_ref()
        .map(|(_, piece, name, _)| (*piece, graph.told("kin.php", piece, name)));
    let proven = |target: &str| told(&[&format!("proven kin.php#{target}")], &[]);
    let refused = |target: &str| {
        let target = format!("possible kin.php#{target}");
        told(&[&target], &[GapReason::NotStated])
    };
    assert_eq!(
        told_of,
        [
            ("it.foo()", proven("Near::foo()")),
            ("it.size", proven("Near::size")),
            ("Near.made()", proven("Near::made()")),
            // What a class takes in is as its own.
            ("it.shout()", proven("Loud::shout()")),
            // The program ends at these, and never goes on to what the class above has.
            ("Near.LIMIT", refused("Near::LIMIT")),
            ("it.word()", refused("Near::word()")),
            ("it.hide()", refused("Near::hide()")),
            ("it.__construct()", refused("Near::__construct()")),
            // On an object the private method of the class that asks comes first.
            ("kin.hide()", proven("Kin::hide()")),
            ("Kin.hide()", proven("Near::hide()")),
            // A class that has the method itself takes no private one of that name in.
            ("den.dig()", proven("Burrow::dig()")),
        ]
    );
}

const CALLED_CLASS: &str = "\
class Kin { fn mk() { 1 } LIM: one; fn alone() { 2 } \
fn ask() { static.mk() static.LIM static.alone() self.mk() } }
class Mid extends Kin { }
class Near extends Mid { fn mk() { 3 } LIM: two; }
";

#[test]
fn a_private_member_of_the_called_class_may_be_the_one_that_a_class_below_has() {
    use DeclarationKind::{Constant, Method, Type};
    use ReferenceRole::{Call, Value};
    let class = |of: Term| declared(TermKind::Class(Box::new(of)));
    let called = || class(declared(TermKind::This));
    let asked = [
        (Call, "static.mk()", "mk", called()),
        (Value, "static.LIM", "LIM", called()),
        (Call, "static.alone()", "alone", called()),
        (Call, "self.mk()", "mk", class(of("Kin"))),
    ];
    let graph = Repository::default()
        .file("kin.php", "Zoo", CALLED_CLASS, |file| {
            let line = |start: &str| {
                let mut lines = CALLED_CLASS.lines();
                lines.find(|line| line.starts_with(start)).unwrap()
            };
            file.declare(Type, line("class Kin"), "Kin");
            for (kind, piece, name) in [
                (Method, "fn mk() { 1 }", "mk"),
                (Constant, "LIM: one;", "LIM"),
                (Method, "fn alone() { 2 }", "alone"),
            ] {
                file.declare(kind, piece, name).visibility = Visibility::Private;
            }
            let ask = "fn ask() { static.mk() static.LIM static.alone() self.mk() }";
            file.declare(Method, ask, "ask");
            let mid = file.declare(Type, line("class Mid"), "Mid");
            stands_under(mid, SupertypeRole::Extends, zoo("Kin"));
            let near = file.declare(Type, line("class Near"), "Near");
            stands_under(near, SupertypeRole::Extends, zoo("Mid"));
            file.declare(Method, "fn mk() { 3 }", "mk");
            file.declare(Constant, "LIM: two;", "LIM");
            for (role, piece, name, receiver) in &asked {
                file.refer(*role, piece, name, member(receiver.clone(), name));
            }
        })
        .graph();
    let told_of = asked
        .each_ref()
        .map(|(_, piece, name, _)| (*piece, graph.told("kin.php", piece, name)));
    let proven = |target: &str| told(&[&format!("proven kin.php#{target}")], &[]);
    let either = |one: &str, other: &str| {
        let both = [one, other].map(|target| format!("possible kin.php#{target}"));
        told(
            &both.each_ref().map(String::as_str),
            &[GapReason::SeveralTargets],
        )
    };
    assert_eq!(
        told_of,
        [
            ("static.mk()", either("Kin::mk()", "Near::mk()")),
            ("static.LIM", either("Kin::LIM", "Near::LIM")),
            // No class below has another one.
            ("static.alone()", proven("Kin::alone()")),
            // The class of the text is meant, whichever one was called.
            ("self.mk()", proven("Kin::mk()")),
        ]
    );
}

#[test]
fn a_member_of_a_type_above_that_stands_in_a_package_is_told_by_its_name_there() {
    use SupertypeRole::{Extends, Implements, Mixes};
    let text = "class Sub { fn ask() { run() } }";
    let told_of = [
        ("a base", Extends, TermKind::This),
        ("a base that is named as such", Extends, TermKind::Parent),
        ("what is taken in", Mixes, TermKind::This),
        ("a contract", Implements, TermKind::This),
    ]
    .map(|(what, role, receiver)| {
        let mut own = a_package("own", Ecosystem::composer(), "");
        own.dependencies = vec![a_dependency("far", &["Far"])];
        let graph = Repository::default()
            .package(own)
            .file("sub.php", "Own", text, |file| {
                let sub = file.declare(DeclarationKind::Type, text, "Sub");
                stands_under(sub, role, imported(namespace("Far"), "Base"));
                file.declare(DeclarationKind::Method, "fn ask() { run() }", "ask");
                let run = member(declared(receiver), "run");
                file.refer(ReferenceRole::Call, "run()", "run", run);
            })
            .graph();
        let outside = graph.resolution("sub.php", "run()", "run").outside;
        let names: Vec<String> = outside.into_iter().map(|one| one.name).collect();
        (what, names)
    });
    let of_base = || vec!["Base::run".to_owned()];
    assert_eq!(
        told_of,
        [
            ("a base", of_base()),
            ("a base that is named as such", of_base()),
            ("what is taken in", of_base()),
            ("a contract", of_base()),
        ]
    );
}

#[test]
fn a_class_that_extends_a_whole_module_leaves_open_what_it_has() {
    let mail = || imported(tree("src"), "mail");
    let text = "import * as mail; class Post extends mail { shut() {} } it.send();";
    let graph = Repository::default()
        .file("src/mail.ts", "src::mail", "function send() {}", |file| {
            file.declare(DeclarationKind::Function, "function send() {}", "send");
        })
        .file("src/post.ts", "src::post", text, |file| {
            file.import("* as mail", Some("mail"), mail()).everything = true;
            let class = "class Post extends mail { shut() {} }";
            let post = file.declare(DeclarationKind::Type, class, "Post");
            stands_under(post, SupertypeRole::Extends, mail());
            file.declare(DeclarationKind::Method, "shut() {}", "shut");
            let post = leads_to(tree("src::post"), "Post", NameGround::SameModule);
            let taken = member(named(post), "send");
            file.refer(ReferenceRole::Call, "it.send()", "send", taken);
        })
        .graph();
    assert_eq!(
        graph.told("src/post.ts", "it.send()", "send"),
        unknown(GapReason::UnresolvedName)
    );
}

#[test]
fn a_private_member_is_out_of_reach_only_where_the_running_program_keeps_to_it() {
    let text = "class Plain { fn own() { 1 } }";
    let asked = |extension: &str| {
        let plain = match extension {
            "php" => imported(namespace("src::plain"), "Plain"),
            _ => imported(tree("src::plain"), "Plain"),
        };
        let at = format!("src/ask.{extension}");
        let graph = Repository::default()
            .file(
                &format!("src/plain.{extension}"),
                "src::plain",
                text,
                |file| {
                    file.declare(DeclarationKind::Type, text, "Plain");
                    file.declare(DeclarationKind::Method, "fn own() { 1 }", "own")
                        .visibility = Visibility::Private;
                },
            )
            .file(&at, "src::ask", "it.own()", |file| {
                let taken = member(named(plain), "own");
                file.refer(ReferenceRole::Call, "it.own()", "own", taken);
            })
            .graph();
        let (targets, gaps) = graph.told(&at, "it.own()", "own");
        let words = targets.iter().map(|target| target.split(' ').next());
        (words.flatten().map(str::to_owned).collect(), gaps)
    };
    assert_eq!(
        ["php", "ts", "py"].map(asked),
        [
            told(&["possible"], &[GapReason::NotStated]),
            told(&["proven"], &[]),
            told(&["proven"], &[]),
        ]
    );
}

const CALLED: &str = "\
class Store { fn __call__() { 1 } }
class Bare { fn open() { 2 } }
fn make() { 3 }
it(1) Store.__call__(it) it(2).open()
";

/// Whoever calls a value names no member, and the place of such a use is that of the bracket.
#[test]
fn a_value_that_is_called_leads_to_what_runs_by_what_the_value_is() {
    use DeclarationKind::{Function, Method, Type};
    let own = |name: &str| leads_to(tree("src::called"), name, NameGround::SameModule);
    let object = |name: &str| named(own(name));
    let class = || declared(TermKind::Class(Box::new(object("Store"))));
    let used = |piece: &str, name: &str, target: Target| {
        Repository::default()
            .file("src/called.py", "src::called", CALLED, |file| {
                let line = |start: &str| CALLED.lines().find(|line| line.starts_with(start));
                file.declare(Type, line("class Store").unwrap(), "Store");
                file.declare(Method, "fn __call__() { 1 }", "__call__");
                file.declare(Type, line("class Bare").unwrap(), "Bare");
                file.declare(Method, "fn open() { 2 }", "open");
                file.declare(Function, "fn make() { 3 }", "make");
                file.refer(ReferenceRole::Call, piece, name, target);
            })
            .graph()
            .told("src/called.py", piece, name)
    };
    let asked =
        |piece: &str, name: &str, receiver: Term| used(piece, name, member(receiver, "__call__"));
    let only_stated = || {
        declared(TermKind::Function {
            result: Box::new(object("Bare")),
        })
    };
    let told_of = [
        ("a class", class()),
        ("a function", declared(TermKind::ValueOf(own("make")))),
        ("a function that nothing declares", only_stated()),
        ("an object that answers", object("Store")),
        ("an object that does not", object("Bare")),
    ]
    .map(|(what, receiver)| (what, asked("it(1)", "(", receiver)));
    let proven = |target: &str| told(&[&format!("proven src/called.py#{target}")], &[]);
    assert_eq!(
        told_of,
        [
            // An object is made of it, and what it says of calling is for its objects.
            ("a class", proven("Store")),
            ("a function", proven("make()")),
            // It answers the call itself, and there is no code of it to lead to.
            ("a function that nothing declares", told(&[], &[])),
            ("an object that answers", proven("Store::__call__()")),
            ("an object that does not", unknown(GapReason::MemberNotHere)),
        ]
    );
    assert_eq!(
        asked("Store.__call__(it)", "__call__", class()),
        proven("Store::__call__()")
    );
    let given = calling(only_stated(), "__call__");
    assert_eq!(
        used("it(2).open()", "open", member(given, "open")),
        proven("Bare::open()")
    );
}
