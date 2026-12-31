//! What is told of a member that nothing here gives to a type that is known.

use yw_code_model::facts::{Declaration, DeclarationKind, NamePath, ReferenceRole, SupertypeRole};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;
use yw_code_model::packages::Package;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::support::{
    Graph, Repository, Told, a_dependency, a_package, calling, declared, directory, imported,
    member, named, package_module, stands_under, told, tree, with_origin,
};

fn builtin(name: &str) -> Term {
    declared(TermKind::Builtin(name.to_owned()))
}

/// A type that the language brings under a name, as an array is.
fn brought(name: &str) -> Term {
    named(NamePath {
        candidates: Vec::new(),
        written: name.to_owned(),
    })
}

fn parameter(name: &str) -> Term {
    declared(TermKind::Parameter {
        name: name.to_owned(),
        bounds: vec![imported(tree("src::lib"), "Named")],
    })
}

fn local(name: &str) -> NamePath {
    imported(tree("src::lib"), name)
}

const LIB: &str = "\
struct Item;
struct Store { fn open() { 1 } fn send() { 2 } }
trait Named { fn name() { 7 } }
trait Shout { fn shout() { 3 } fn cry() { 4 } }
class Base {}
class Below extends Base { fn send() { 5 } }
impl Shout for it { fn shout() { 6 } }
";

/// Types and a contract that a block fulfils for one of them, or for every type.
fn world(block: Option<Term>) -> Repository {
    let line = |start: &str| LIB.lines().find(|line| line.starts_with(start)).unwrap();
    Repository::default().file("src/lib.rs", "src::lib", LIB, |file| {
        use DeclarationKind::{Implementation, Method, Trait, Type};
        file.declare(Type, line("struct Item"), "Item");
        file.declare(Type, line("struct Store"), "Store");
        file.declare(Method, "fn open() { 1 }", "open");
        file.declare(Method, "fn send() { 2 }", "send");
        file.declare(Trait, line("trait Named"), "Named");
        file.declare(Method, "fn name() { 7 }", "name");
        file.declare(Trait, line("trait Shout"), "Shout");
        file.declare(Method, "fn shout() { 3 }", "shout");
        file.declare(Method, "fn cry() { 4 }", "cry");
        file.declare(Type, line("class Base"), "Base");
        let below = file.declare(Type, line("class Below"), "Below");
        stands_under(below, SupertypeRole::Extends, local("Base"));
        file.declare(Method, "fn send() { 5 }", "send");
        if let Some(of) = block {
            let block = file.declare(Implementation, line("impl Shout"), "it");
            of_type(block, of);
            block.contract = Some(local("Shout"));
            file.declare(Method, "fn shout() { 6 }", "shout");
        }
    })
}

fn of_type(block: &mut Declaration, of: Term) {
    let path = match &of.kind {
        TermKind::Named { path, .. } => path.clone(),
        TermKind::Builtin(name) | TermKind::Parameter { name, .. } => NamePath {
            candidates: Vec::new(),
            written: name.clone(),
        },
        other => panic!("no block is of {other:?}"),
    };
    block.target = Some(path);
    block.result = of;
}

fn calls(world: Repository, receiver: Term, name: &str) -> Graph {
    let text = format!("it.{name}()");
    world
        .file(
            "src/ask.rs",
            "src::ask",
            &text,
            |file: &mut FactsBuilder| {
                file.refer(ReferenceRole::Call, &text, name, member(receiver, name));
            },
        )
        .graph()
}

fn called(world: Repository, receiver: Term, name: &str) -> Told {
    calls(world, receiver, name).told("src/ask.rs", &format!("it.{name}()"), name)
}

/// How many places are told as ones that perhaps use `Store::send`.
fn open_places(world: Repository, receiver: Term) -> usize {
    let graph = calls(world, receiver, "send");
    let send = graph.symbol("src/lib.rs#Store::send()");
    let uses = graph.engine().uses_of(send, None, 10).unwrap();
    assert!(uses.proven.is_empty() && uses.possible.is_empty());
    uses.unresolved.len()
}

#[test]
fn a_member_of_a_known_type_that_nothing_here_gives_it_is_no_use_of_ours() {
    let assumed = with_origin(Origin::Assumed, builtin("str").kind);
    let perhaps = with_origin(Origin::Assumed, named(local("Item")).kind);
    let class = declared(TermKind::Class(Box::new(named(local("Item")))));
    for (receiver, reason, open) in [
        (builtin("str"), GapReason::MemberNotHere, 0),
        (brought("[_]"), GapReason::MemberNotHere, 0),
        (named(local("Item")), GapReason::MemberNotHere, 0),
        (class, GapReason::MemberNotHere, 0),
        // The type is only assumed, or not here, or says nothing of what a value is.
        (assumed, GapReason::UnresolvedName, 1),
        (perhaps, GapReason::UnresolvedName, 1),
        (named(local("Gone")), GapReason::UnresolvedName, 1),
        (builtin("object"), GapReason::UnresolvedName, 1),
        // A type of ours is written so where the text does not say which one.
        (brought("Item"), GapReason::UnresolvedName, 1),
        // An object of the type may be one of the type below it.
        (named(local("Base")), GapReason::UnresolvedName, 1),
    ] {
        let words = format!("{receiver:?}");
        let of = |receiver| calls(world(None), receiver, "send");
        let told_of = of(receiver.clone()).told("src/ask.rs", "it.send()", "send");
        assert_eq!(told_of, told(&[], &[reason]), "{words}");
        assert_eq!(open_places(world(None), receiver), open, "{words}");
    }
}

#[test]
fn what_a_package_gives_a_type_does_not_hide_that_code_here_may_have_the_member() {
    let text = "\
class Node extends Model {}
class Leaf extends Node { fn send() { 1 } }
class Desk {}
impl Port for Desk {}
class Small extends Desk { fn send() { 2 } }
class Guard {}
impl Port for Guard {}
impl Deref for Guard {}
class Lone extends Model {}
";
    let own = |name: &str| imported(tree("src::over"), name);
    let far = |name: &str| imported(package_module("far", ""), name);
    let over = || {
        let mut package = a_package("own", Ecosystem::cargo(), "");
        package.dependencies = vec![a_dependency("far", &[])];
        let world = world(None).package(package);
        world.file("src/over.rs", "src::over", text, |file| {
            use DeclarationKind::{Implementation, Method, Type};
            let line = |start: &str| text.lines().find(|line| line.starts_with(start)).unwrap();
            for (name, base) in [
                ("Node", Some(far("Model"))),
                ("Leaf", Some(own("Node"))),
                ("Desk", None),
                ("Small", Some(own("Desk"))),
                ("Guard", None),
                ("Lone", Some(far("Model"))),
            ] {
                let declared = file.declare(Type, line(&format!("class {name}")), name);
                if let Some(base) = base {
                    stands_under(declared, SupertypeRole::Extends, base);
                }
            }
            file.declare(Method, "fn send() { 1 }", "send");
            file.declare(Method, "fn send() { 2 }", "send");
            let deref = imported(package_module("std", "ops"), "Deref");
            for (piece, name, contract) in [
                ("impl Port for Desk {}", "Desk", far("Port")),
                ("impl Port for Guard {}", "Guard", far("Port")),
                ("impl Deref for Guard {}", "Guard", deref),
            ] {
                let block = file.declare(Implementation, piece, name);
                of_type(block, named(own(name)));
                block.contract = Some(contract);
            }
        })
    };
    let told_of = ["Node", "Desk", "Guard", "Lone"].map(|name| {
        let receiver = || named(own(name));
        let (targets, gaps) = called(over(), receiver(), "send");
        (name, targets.len(), gaps, open_places(over(), receiver()))
    });
    let perhaps_here = || vec![GapReason::UnresolvedName, GapReason::ExternalPackage];
    assert_eq!(
        told_of,
        [
            // A type below has it: one that extends a type of the package, or fulfils a contract.
            ("Node", 0, perhaps_here(), 1),
            ("Desk", 0, perhaps_here(), 1),
            // It hands on the members of what it stands for.
            ("Guard", 0, perhaps_here(), 1),
            ("Lone", 0, vec![GapReason::ExternalPackage], 0),
        ]
    );
}

/// A type outside, of the standard library or of a package, with what it holds.
fn holding(package: &str, held: Term) -> Term {
    let guard = imported(package_module(package, "sync"), "Guard");
    declared(TermKind::Named {
        path: guard,
        arguments: vec![held],
    })
}

#[test]
fn what_holds_a_type_of_ours_may_hand_on_its_members() {
    let ours = |name: &str| named(local(name));
    let listed = || {
        let mut own = a_package("own", Ecosystem::cargo(), "");
        own.dependencies = vec![a_dependency("far", &[])];
        world(None).package(own)
    };
    for (receiver, reason, open) in [
        (holding("std", ours("Store")), GapReason::ExternalPackage, 1),
        (holding("far", ours("Store")), GapReason::ExternalPackage, 1),
        (
            holding("std", holding("std", ours("Store"))),
            GapReason::ExternalPackage,
            1,
        ),
        (holding("std", ours("Item")), GapReason::MemberNotHere, 0),
        (holding("far", ours("Item")), GapReason::ExternalPackage, 0),
    ] {
        let words = format!("{receiver:?}");
        let told_of = called(listed(), receiver.clone(), "send");
        assert_eq!(told_of, told(&[], &[reason]), "{words}");
        assert_eq!(open_places(listed(), receiver), open, "{words}");
    }
}

#[test]
fn the_result_of_a_member_that_is_not_here_may_be_of_any_type() {
    let trimmed = || calling(builtin("str"), "trim");
    let unknown = told(&[], &[GapReason::UnknownReceiver]);
    assert_eq!(called(world(None), trimmed(), "send"), unknown);
    assert_eq!(open_places(world(None), trimmed()), 1);
}

#[test]
fn a_type_of_a_file_that_was_not_read_whole_may_have_any_member() {
    let text = "struct Torn; impl To";
    let world = world(None).file("src/torn.rs", "src::torn", text, |file| {
        file.declare(DeclarationKind::Type, "struct Torn;", "Torn");
        file.gap(GapReason::GrammarError, "impl To");
    });
    assert_eq!(
        called(world, named(imported(tree("src::torn"), "Torn")), "send"),
        told(&[], &[GapReason::GrammarError])
    );
}

#[test]
fn the_gap_says_the_type_and_the_member() {
    let graph = calls(world(None), builtin("str"), "send");
    let resolution = graph.resolution("src/ask.rs", "it.send()", "send");
    let details: Vec<_> = resolution
        .gaps
        .iter()
        .map(|gap| gap.detail.as_deref())
        .collect();
    assert_eq!(details, [Some("str::send")]);
}

#[test]
fn a_block_for_a_type_of_the_language_or_for_every_type_may_give_the_member() {
    let own = |of: &str| format!("possible src/lib.rs#<{of} as Shout>::shout()");
    let (of_str, of_slice, of_every) = (own("str"), own("[_]"), own("T"));
    let promised = "possible src/lib.rs#Shout::cry()";
    let unsure = |target: &str| told(&[target], &[GapReason::NotStated]);
    let none = || told(&[], &[GapReason::UnresolvedName]);
    for (block, receiver, name, expected) in [
        (builtin("str"), builtin("str"), "shout", unsure(&of_str)),
        (builtin("str"), builtin("str"), "cry", unsure(promised)),
        (brought("[_]"), brought("[_]"), "shout", unsure(&of_slice)),
        (parameter("T"), builtin("str"), "shout", unsure(&of_every)),
        (
            parameter("T"),
            named(local("Item")),
            "shout",
            unsure(&of_every),
        ),
        (
            parameter("T"),
            named(local("Item")),
            "cry",
            unsure(promised),
        ),
        // A contract here promises the member, and something may fulfil it that is not seen.
        (builtin("str"), builtin("u8"), "shout", none()),
    ] {
        let words = format!("{block:?} {receiver:?} {name}");
        let told_of = called(world(Some(block)), receiver, name);
        assert_eq!(told_of, expected, "{words}");
    }
}

#[test]
fn a_type_of_a_package_has_what_blocks_here_give_it_beside_what_is_its_own() {
    let list_of = |package: &str, name: &str| named(imported(package_module(package, "vec"), name));
    let list = |name: &str| list_of("std", name);
    let outside = &[GapReason::NotStated, GapReason::ExternalPackage][..];
    let own = "possible src/lib.rs#<Vec as Shout>::shout()";
    for (receiver, name, expected) in [
        ("Vec", "shout", told(&[own], outside)),
        ("Deque", "shout", told(&[], &[GapReason::ExternalPackage])),
        ("Vec", "gone", told(&[], &[GapReason::MemberNotHere])),
    ] {
        let world = world(Some(list("Vec")));
        assert_eq!(
            called(world, list(receiver), name),
            expected,
            "{receiver} {name}"
        );
    }
    let namesake = called(world(Some(list("Vec"))), list_of("far", "Vec"), "shout");
    assert_eq!(namesake, told(&[], &[GapReason::ExternalPackage]));
    let mut own = a_package("own", Ecosystem::cargo(), "");
    own.dependencies = vec![a_dependency("far", &[])];
    let listed = world(Some(list_of("far", "Vec"))).package(own);
    let other = named(imported(package_module("far", "other"), "Vec"));
    assert_eq!(
        called(listed, other, "shout"),
        told(&[], &[GapReason::ExternalPackage])
    );
    // A type that is only assumed is outside all the same.
    let assumed = with_origin(Origin::Assumed, list("Vec").kind);
    let expected = told(&[], &[GapReason::ExternalPackage]);
    assert_eq!(called(world(None), assumed, "gone"), expected);
}

const OWN: &str = "\
struct Item { fn shout() { 1 } }
struct Quiet;
trait Loud { fn shout() { 2 } fn cry() { 3 } }
impl Loud for Quiet { fn shout() { 4 } }
struct Bold;
impl Shout for Bold { fn shout() { 5 } }
";

/// The object may be taken as a value first, and which of two contracts the place brings in is not
/// told.
#[test]
fn a_block_for_every_type_may_give_what_a_type_has_itself_or_by_another_contract() {
    use DeclarationKind::{Implementation, Method, Trait, Type};
    let own = |name: &str| imported(tree("src::own"), name);
    let world = || {
        world(Some(parameter("T"))).file("src/own.rs", "src::own", OWN, |file| {
            let line = |start: &str| OWN.lines().find(|line| line.starts_with(start)).unwrap();
            file.declare(Type, line("struct Item"), "Item");
            file.declare(Method, "fn shout() { 1 }", "shout");
            file.declare(Type, line("struct Quiet"), "Quiet");
            file.declare(Trait, line("trait Loud"), "Loud");
            file.declare(Method, "fn shout() { 2 }", "shout");
            file.declare(Method, "fn cry() { 3 }", "cry");
            let block = file.declare(Implementation, line("impl Loud"), "Quiet");
            of_type(block, named(own("Quiet")));
            block.contract = Some(own("Loud"));
            file.declare(Method, "fn shout() { 4 }", "shout");
            file.declare(Type, line("struct Bold"), "Bold");
            let block = file.declare(Implementation, line("impl Shout"), "Bold");
            of_type(block, named(own("Bold")));
            block.contract = Some(local("Shout"));
            file.declare(Method, "fn shout() { 5 }", "shout");
        })
    };
    let object = |name: &str| named(own(name));
    let path = declared(TermKind::Class(Box::new(object("Item"))));
    let told_of = [
        ("a value", object("Item"), "shout"),
        ("a path", path, "shout"),
        ("by a block", object("Quiet"), "shout"),
        ("by the contract", object("Quiet"), "cry"),
        ("by the same contract", object("Bold"), "shout"),
    ]
    .map(|(what, receiver, name)| (what, called(world(), receiver, name)));
    let either = |every: &str, own: &str| {
        let every = format!("possible src/lib.rs#{every}()");
        let own = format!("possible src/own.rs#{own}()");
        let gaps = [GapReason::NotStated, GapReason::SeveralTargets];
        told(&[&every, &own], &gaps)
    };
    assert_eq!(
        told_of,
        [
            ("a value", either("<T as Shout>::shout", "Item::shout")),
            ("a path", told(&["proven src/own.rs#Item::shout()"], &[])),
            (
                "by a block",
                either("<T as Shout>::shout", "<Quiet as Loud>::shout")
            ),
            ("by the contract", either("Shout::cry", "Loud::cry")),
            // No type has two blocks for one contract.
            (
                "by the same contract",
                told(&["proven src/own.rs#<Bold as Shout>::shout()"], &[])
            ),
        ]
    );
}

const EVERY: &str = "\
trait Shout { fn shout() { 1 } fn cry() { 2 } }
impl Shout for T { fn shout() { 3 } }
impl Far for T { fn roar() { 4 } }
";

const ASK: &str = "\
struct Item { fn shout() { 5 } fn cry() { 6 } fn roar() { 7 } }
struct Bare;
item.shout() item.cry() item.roar() bare.shout() text.shout()
";

/// Where the calls of one file lead. The directory `every` has the blocks for every type.
fn from_beside(at: &str, packages: Vec<Package>) -> Vec<(&'static str, Told)> {
    use DeclarationKind::{Implementation, Method, Trait, Type};
    let every = |name: &str| imported(tree("every"), name);
    let own = |name: &str| named(imported(tree("ask"), name));
    let calls = [
        ("item.shout()", "shout", own("Item")),
        ("item.cry()", "cry", own("Item")),
        ("item.roar()", "roar", own("Item")),
        ("bare.shout()", "shout", own("Bare")),
        ("text.shout()", "shout", builtin("str")),
    ];
    let repository = Repository::default()
        .file("every/src/lib.rs", "every", EVERY, |file| {
            let line = |start: &str| EVERY.lines().find(|line| line.starts_with(start)).unwrap();
            file.declare(Trait, line("trait Shout"), "Shout");
            file.declare(Method, "fn shout() { 1 }", "shout");
            file.declare(Method, "fn cry() { 2 }", "cry");
            for (start, contract, piece, name) in [
                ("impl Shout", every("Shout"), "fn shout() { 3 }", "shout"),
                (
                    "impl Far",
                    imported(package_module("far", "far"), "Far"),
                    "fn roar() { 4 }",
                    "roar",
                ),
            ] {
                let block = file.declare(Implementation, line(start), "T");
                of_type(block, parameter("T"));
                block.contract = Some(contract);
                file.declare(Method, piece, name);
            }
        })
        .file(at, "ask", ASK, |file| {
            let line = |start: &str| ASK.lines().find(|line| line.starts_with(start)).unwrap();
            file.declare(Type, line("struct Item"), "Item");
            file.declare(Method, "fn shout() { 5 }", "shout");
            file.declare(Method, "fn cry() { 6 }", "cry");
            file.declare(Method, "fn roar() { 7 }", "roar");
            file.declare(Type, line("struct Bare"), "Bare");
            for (piece, name, receiver) in &calls {
                let taken = member(receiver.clone(), name);
                file.refer(ReferenceRole::Call, piece, name, taken);
            }
        });
    let graph = packages
        .into_iter()
        .fold(repository, Repository::package)
        .graph();
    calls
        .map(|(piece, name, _)| (piece, graph.told(at, piece, name)))
        .to_vec()
}

/// A method of a contract is called only where the contract can be named.
#[test]
fn a_block_for_every_type_counts_only_where_its_contract_may_be_brought_in() {
    let package = |at: &str, needed: &[&str]| {
        let mut package = a_package(at, Ecosystem::cargo(), at);
        package.dependencies = needed
            .iter()
            .map(|needed| {
                let mut dependency = a_dependency(needed, &[]);
                dependency.local = Some(directory(needed));
                dependency
            })
            .collect();
        package
    };
    let every = || package("every", &[]);
    let mut for_tests = package("ask", &["every"]);
    for_tests.dependencies[0].development = true;
    let mut by_name = package("ask", &["every"]);
    by_name.dependencies[0].local = None;
    let ask = "ask/src/lib.rs";
    let through = |last: &[&str]| vec![every(), package("ask", &["mid"]), package("mid", last)];
    let of_npm = a_package("ask", Ecosystem::npm(), "ask");
    let rows = [
        ("the same package", "every/src/ask.rs", vec![every()], true),
        (
            "directly",
            ask,
            vec![every(), package("ask", &["every"])],
            true,
        ),
        ("for tests", ask, vec![every(), for_tests], true),
        // The build may put the package that is here in the place of a released one.
        ("by its name", ask, vec![every(), by_name], true),
        ("through a third", ask, through(&["every"]), true),
        ("no manifest at the place", ask, vec![every()], true),
        (
            "no manifest at the contract",
            ask,
            vec![package("ask", &[])],
            true,
        ),
        ("another ecosystem", ask, vec![every(), of_npm], true),
        ("not at all", ask, vec![every(), package("ask", &[])], false),
        // Two packages may need each other for their tests.
        ("not through a circle", ask, through(&["ask"]), false),
        (
            "the other way round",
            ask,
            vec![package("every", &["ask"]), package("ask", &[])],
            false,
        ),
    ];
    for (what, at, packages, may_be_brought_in) in rows {
        let either = |every: &str, name: &str| {
            let mut targets = [
                format!("possible every/src/lib.rs#{every}::{name}()"),
                format!("possible {at}#Item::{name}()"),
            ];
            targets.sort();
            let gaps = [GapReason::NotStated, GapReason::SeveralTargets];
            told(&targets.each_ref().map(String::as_str), &gaps)
        };
        let own = |name: &str| told(&[&format!("proven {at}#Item::{name}()")], &[]);
        let given = || {
            let target = "possible every/src/lib.rs#<T as Shout>::shout()";
            told(&[target], &[GapReason::NotStated])
        };
        let none = || told(&[], &[GapReason::UnresolvedName]);
        // Of a contract that is not here nothing says who may bring it in.
        let far = ("item.roar()", either("<T as Far>", "roar"));
        let expected = if may_be_brought_in {
            vec![
                ("item.shout()", either("<T as Shout>", "shout")),
                ("item.cry()", either("Shout", "cry")),
                far,
                ("bare.shout()", given()),
                ("text.shout()", given()),
            ]
        } else {
            vec![
                ("item.shout()", own("shout")),
                ("item.cry()", own("cry")),
                far,
                ("bare.shout()", none()),
                ("text.shout()", none()),
            ]
        };
        assert_eq!(from_beside(at, packages), expected, "{what}");
    }
}

#[test]
fn the_object_of_a_block_for_every_type_has_what_the_block_asks_of_the_type() {
    let text = "impl Shout for T { fn all() { this.name(); this.cry(); } }";
    let world = world(None).file("src/every.rs", "src::every", text, |file| {
        let block = file.declare(DeclarationKind::Implementation, text, "T");
        of_type(block, parameter("T"));
        block.contract = Some(local("Shout"));
        let all = "fn all() { this.name(); this.cry(); }";
        file.declare(DeclarationKind::Method, all, "all");
        let this = || declared(TermKind::This);
        for name in ["name", "cry"] {
            let taken = member(this(), name);
            file.refer(ReferenceRole::Call, &format!("this.{name}"), name, taken);
        }
    });
    let graph = world.graph();
    assert_eq!(
        graph.told("src/every.rs", "this.name", "name"),
        told(&["proven src/lib.rs#Named::name()"], &[])
    );
    assert_eq!(
        graph.told("src/every.rs", "this.cry", "cry"),
        told(
            &["possible src/lib.rs#Shout::cry()"],
            &[GapReason::NotStated]
        )
    );
}
