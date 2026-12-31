//! What may run in place of what is called.

use std::collections::BTreeSet;

use yw_code_model::evidence::Confidence;
use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole, Target, Visibility,
};
use yw_code_model::fakes::leads_to;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Ecosystem;
use yw_code_model::packages::SourceRoot;
use yw_code_model::reader::Used;
use yw_code_model::terms::{Origin, TermKind};

use super::support::{
    Graph, Repository, a_package, a_root, candidate, declared, imported, label_of, member, named,
    namespace, one_of, package_module, path, result_of, stands_under, told, tree, under,
    with_origin,
};

fn listed(graph: &Graph, symbol: &str) -> Vec<String> {
    graph
        .engine()
        .implementations_of(graph.symbol(symbol))
        .unwrap()
        .iter()
        .map(|one| {
            let test = if one.test { "test " } else { "" };
            let sure = if one.confidence == Confidence::Proven {
                ""
            } else {
                "perhaps "
            };
            format!("{test}{sure}{}", label_of(&one.declaration))
        })
        .collect()
}

#[test]
fn a_call_through_a_trait_leads_to_the_trait_and_its_implementations_stand_apart() {
    let transport = "\
trait Transport { fn send(&self); }
struct Client;
impl Transport for Client { fn send(&self) {} }
fn run(t: &dyn Transport) { t.send(); }
";
    let tests = "struct Mock; impl Transport for Mock { fn send(&self) { } }";
    let own = |name: &str| leads_to(tree("src"), name, NameGround::SameFile);
    let graph = Repository::default()
        // The file with the test comes first, so that the order is no accident of the paths.
        .file("src/a_tests.rs", "src::a_tests", tests, |file| {
            file.declare(DeclarationKind::Type, "struct Mock;", "Mock")
                .test = true;
            let piece = "impl Transport for Mock { fn send(&self) { } }";
            let mock = file.declare(DeclarationKind::Implementation, piece, "Mock");
            mock.test = true;
            let mocked = tree("src::a_tests");
            mock.target = Some(leads_to(mocked, "Mock", NameGround::SameFile));
            let glob = candidate(tree("src"), "Transport", NameGround::Glob, 1);
            mock.contract = Some(one_of(vec![glob]));
            file.declare(DeclarationKind::Method, "fn send(&self) { }", "send")
                .test = true;
        })
        .file("src/lib.rs", "src", transport, |file| {
            let contract = "trait Transport { fn send(&self); }";
            file.declare(DeclarationKind::Trait, contract, "Transport");
            // An item of a trait has no visibility of its own.
            file.declare(DeclarationKind::Method, "fn send(&self);", "send")
                .visibility = Visibility::Private;
            file.declare(DeclarationKind::Type, "struct Client;", "Client");
            let piece = "impl Transport for Client { fn send(&self) {} }";
            let client = file.declare(DeclarationKind::Implementation, piece, "Client");
            client.target = Some(own("Client"));
            client.contract = Some(own("Transport"));
            file.declare(DeclarationKind::Method, "fn send(&self) {}", "send");
            let run = "fn run(t: &dyn Transport) { t.send(); }";
            file.declare(DeclarationKind::Function, run, "run");
            let receiver = named(own("Transport"));
            file.refer(
                ReferenceRole::Call,
                "t.send()",
                "send",
                member(receiver, "send"),
            );
        })
        .graph();
    assert_eq!(
        graph.told("src/lib.rs", "t.send()", "send"),
        told(&["proven src/lib.rs#Transport::send()"], &[])
    );
    assert_eq!(
        listed(&graph, "src/lib.rs#Transport::send()"),
        [
            "src/lib.rs#<Client as Transport>::send()",
            "test src/a_tests.rs#<Mock as Transport>::send()",
        ]
    );
    let first = &graph
        .engine()
        .implementations_of(graph.symbol("src/lib.rs#Transport::send()"))
        .unwrap()[0];
    assert!(first.chosen_by.contains("Client"), "{}", first.chosen_by);
    assert!(!first.evidence.is_empty());
}

const CLASSES: &str = "\
interface Finder { fn find(); }
interface Deep extends Finder { fn find(); fn dive(); }
class Base { fn find() { 1 } fn own() { 2 } }
class Shelf extends Base implements Finder { fn own() { 3 } }
class Diver implements Deep { fn find() { 4 } }
class Under extends Diver { fn find() { 5 } }
class Namesake { fn find() { 6 } }
class Idle extends Base { }
";

fn classes() -> Graph {
    use DeclarationKind::{Interface, Method, Type};
    use SupertypeRole::{Extends, Implements};
    let own = |name: &str| -> NamePath { leads_to(namespace("Acme"), name, NameGround::SameFile) };
    let line = |start: &str| {
        CLASSES
            .lines()
            .find(|line| line.starts_with(start))
            .unwrap()
    };
    Repository::default()
        .file("a.php", "Acme", CLASSES, |file| {
            file.declare(Interface, line("interface Finder"), "Finder");
            file.declare(Method, "fn find(); }", "find");
            let deep = file.declare(Interface, line("interface Deep"), "Deep");
            stands_under(deep, Extends, own("Finder"));
            file.declare(Method, "fn find(); fn dive();", "find");
            file.declare(Type, line("class Base"), "Base");
            file.declare(Method, "fn find() { 1 }", "find");
            file.declare(Method, "fn own() { 2 }", "own").visibility = Visibility::Private;
            let shelf = file.declare(Type, line("class Shelf"), "Shelf");
            stands_under(shelf, Extends, own("Base"));
            stands_under(shelf, Implements, own("Finder"));
            file.declare(Method, "fn own() { 3 }", "own");
            let diver = file.declare(Type, line("class Diver"), "Diver");
            stands_under(diver, Implements, own("Deep"));
            file.declare(Method, "fn find() { 4 }", "find");
            let below = file.declare(Type, line("class Under"), "Under");
            stands_under(below, Extends, own("Diver"));
            file.declare(Method, "fn find() { 5 }", "find");
            file.declare(Type, line("class Namesake"), "Namesake");
            file.declare(Method, "fn find() { 6 }", "find");
            let idle = file.declare(Type, line("class Idle"), "Idle");
            stands_under(idle, Extends, own("Base"));
        })
        .graph()
}

#[test]
fn what_may_run_is_the_nearest_method_of_every_type_that_stands_under_the_called_one() {
    let graph = classes();
    for (symbol, expected) in [
        // A type may fulfil a contract by a method that it inherits.
        (
            "a.php#Finder::find()",
            &[
                "a.php#Base::find()",
                "a.php#Diver::find()",
                "a.php#Under::find()",
            ][..],
        ),
        ("a.php#Diver::find()", &["a.php#Under::find()"]),
        ("a.php#Base::find()", &[]),
        ("a.php#Base::own()", &[]),
        ("a.php#Diver", &["a.php#Under"]),
        (
            "a.php#Finder",
            &["a.php#Shelf", "a.php#Diver", "a.php#Under"],
        ),
    ] {
        assert_eq!(listed(&graph, symbol), expected, "{symbol}");
    }
}

#[test]
fn what_stands_in_a_root_for_tests_is_told_as_a_test() {
    let mut package = a_package("acme/shop", Ecosystem::composer(), "");
    package.roots = vec![
        a_root("src", "Acme"),
        SourceRoot {
            test: true,
            ..a_root("tests", "Acme::Tests")
        },
    ];
    let text = "class Fake { fn find() {} }";
    let graph = Repository::default()
        .package(package)
        .file(
            "src/Finder.php",
            "Acme",
            "interface Finder { fn find(); }",
            |file| {
                let piece = "interface Finder { fn find(); }";
                file.declare(DeclarationKind::Interface, piece, "Finder");
                file.declare(DeclarationKind::Method, "fn find();", "find");
            },
        )
        .file("tests/Fake.php", "Acme::Tests", text, |file| {
            let fake = file.declare(DeclarationKind::Type, text, "Fake");
            fake.conditions = under(&["debug"]);
            let finder = imported(namespace("Acme"), "Finder");
            stands_under(fake, SupertypeRole::Implements, finder);
            file.declare(DeclarationKind::Method, "fn find() {}", "find")
                .conditions = under(&["debug"]);
        })
        .graph();
    let found = graph
        .engine()
        .implementations_of(graph.symbol("src/Finder.php#Finder::find()"))
        .unwrap();
    assert!(found[0].test);
    assert!(
        found[0].chosen_by.contains("debug"),
        "{}",
        found[0].chosen_by
    );
}

#[test]
fn a_block_for_another_name_of_a_type_is_one_of_the_type() {
    let text =
        "trait Go { fn go(); } type Far = Client; struct Client; impl Go for Far { fn go() {} }";
    let graph = Repository::default()
        .file("src/a.rs", "src::a", text, |file| {
            let own = |name: &str| leads_to(tree("src::a"), name, NameGround::SameFile);
            file.declare(DeclarationKind::Trait, "trait Go { fn go(); }", "Go");
            file.declare(DeclarationKind::Method, "fn go();", "go");
            file.declare(DeclarationKind::Alias, "type Far = Client;", "Far")
                .result = named(own("Client"));
            file.declare(DeclarationKind::Type, "struct Client;", "Client");
            let piece = "impl Go for Far { fn go() {} }";
            let block = file.declare(DeclarationKind::Implementation, piece, "Far");
            block.target = Some(own("Far"));
            block.contract = Some(own("Go"));
            file.declare(DeclarationKind::Method, "fn go() {}", "go");
        })
        .graph();
    assert_eq!(listed(&graph, "src/a.rs#Go"), ["src/a.rs#Client"]);
}

const HELD: &str = "\
class Store { def save() { 1 } }
Late = Store
Later = Late
Named: TypeAlias = Store
class Holder { Kind = Store }
def typed() -> type[Store]
Made = typed()
Open = pick(Store)
class Plain(Store) { def save() { 2 } }
class ByLate(Late) { def save() { 3 } }
class ByLater(Later) { def save() { 4 } }
class ByKind(Holder.Kind) { def save() { 5 } }
class ByMade(Made) { def save() { 6 } }
class ByOpen(Open) { def save() { 7 } }
class ByNamed(Named) { def save() { 9 } }
class Apart { def save() { 8 } }
";

#[test]
fn a_class_whose_base_a_variable_or_a_field_holds_may_run_in_the_place_of_the_base() {
    use DeclarationKind::{Alias, Constant, Field, Function, Method, Type};
    let local = |name: &str| leads_to(tree("shapes"), name, NameGround::SameFile);
    let far = "class Far(Late) { def save() { 10 } }";
    let foreign = "class Foreign(Open) { def save() { 11 } }";
    let namesake = "Open = pick(Other); class Namesake(Open) { def save() { 12 } }";
    let through = "class Through(shelf.Kind) { def save() { 13 } }";
    let graph = Repository::default()
        .file("shapes.py", "shapes", HELD, |file| {
            let line = |start: &str| HELD.lines().find(|line| line.starts_with(start)).unwrap();
            file.declare(Type, line("class Store"), "Store");
            file.declare(Method, "def save() { 1 }", "save");
            file.declare(Type, line("class Holder"), "Holder");
            for (kind, piece, name, value, held) in [
                (Constant, "Late = Store", "Late", "Late = Store", "Store"),
                (Constant, "Later = Late", "Later", "= Late", "Late"),
                (Field, "Kind = Store", "Kind", "Kind = Store", "Store"),
            ] {
                file.declare(kind, piece, name).result =
                    with_origin(Origin::Inferred, TermKind::ValueOf(local(held)));
                file.refer(ReferenceRole::Value, value, held, Target::Path(local(held)));
            }
            let typed = declared(TermKind::Class(Box::new(named(local("Store")))));
            let made = with_origin(Origin::Inferred, result_of(local("typed")).kind);
            let open = with_origin(
                Origin::Inferred,
                TermKind::Unknown(GapReason::UnknownReceiver),
            );
            for (kind, piece, name, result, role, value, of) in [
                (
                    Function,
                    line("def typed"),
                    "typed",
                    typed,
                    ReferenceRole::Type,
                    "type[Store]",
                    "Store",
                ),
                (
                    Constant,
                    "Made = typed()",
                    "Made",
                    made,
                    ReferenceRole::Call,
                    "= typed()",
                    "typed",
                ),
                (
                    Constant,
                    "Open = pick(Store)",
                    "Open",
                    open,
                    ReferenceRole::Value,
                    "pick(Store)",
                    "Store",
                ),
            ] {
                file.declare(kind, piece, name).result = result;
                file.refer(role, value, of, Target::Path(local(of)));
            }
            file.declare(Alias, "Named: TypeAlias = Store", "Named")
                .result = named(local("Store"));
            let stated = Target::Path(local("Store"));
            file.refer(ReferenceRole::Type, "TypeAlias = Store", "Store", stated);
            let kind = imported(tree("shapes::Holder"), "Kind");
            for (name, base, body) in [
                ("Plain", local("Store"), 2),
                ("ByLate", local("Late"), 3),
                ("ByLater", local("Later"), 4),
                ("ByKind", kind, 5),
                ("ByMade", local("Made"), 6),
                ("ByOpen", local("Open"), 7),
                ("ByNamed", local("Named"), 9),
            ] {
                let class = file.declare(Type, line(&format!("class {name}(")), name);
                stands_under(class, SupertypeRole::Extends, base);
                file.declare(Method, &format!("def save() {{ {body} }}"), "save");
            }
            file.declare(Type, line("class Apart"), "Apart");
            file.declare(Method, "def save() { 8 }", "save");
        })
        .file("far.py", "far", far, |file| {
            let late = || imported(tree("shapes"), "Late");
            let class = file.declare(Type, far, "Far");
            stands_under(class, SupertypeRole::Extends, late());
            file.declare(Method, "def save() { 10 }", "save");
        })
        // Both name something else that is called as one of the variables is.
        .file("foreign.py", "foreign", foreign, |file| {
            let class = file.declare(Type, foreign, "Foreign");
            let open = imported(package_module("orm", ""), "Open");
            stands_under(class, SupertypeRole::Extends, open);
            file.declare(Method, "def save() { 11 }", "save");
        })
        .file("namesake.py", "namesake", namesake, |file| {
            file.declare(Constant, "Open = pick(Other)", "Open").result = with_origin(
                Origin::Inferred,
                TermKind::Unknown(GapReason::UnknownReceiver),
            );
            let text = "class Namesake(Open) { def save() { 12 } }";
            let class = file.declare(Type, text, "Namesake");
            let open = leads_to(tree("namesake"), "Open", NameGround::SameFile);
            stands_under(class, SupertypeRole::Extends, open);
            file.declare(Method, "def save() { 12 }", "save");
        })
        // The attribute is taken of an object, through which no name leads.
        .file("through.py", "through", through, |file| {
            let class = file.declare(Type, through, "Through");
            let kind = imported(tree("shapes::shelf"), "Kind");
            stands_under(class, SupertypeRole::Extends, kind);
            file.declare(Method, "def save() { 13 }", "save");
        })
        .graph();
    assert_eq!(
        listed(&graph, "shapes.py#Store::save()"),
        [
            "perhaps far.py#Far::save()",
            "shapes.py#Plain::save()",
            "perhaps shapes.py#ByLate::save()",
            "perhaps shapes.py#ByLater::save()",
            "perhaps shapes.py#ByKind::save()",
            "perhaps shapes.py#ByMade::save()",
            // Nothing says what is made of the type.
            "perhaps shapes.py#ByOpen::save()",
            // Another name of the type is the type.
            "shapes.py#ByNamed::save()",
            "perhaps through.py#Through::save()",
        ]
    );
}

/// A class that this many variables of a file have an object of, and that two others hold. One more names
/// the class, and holds what a function of another file makes of it.
fn fields(count: usize) -> Graph {
    use DeclarationKind::{Constant, Function, Method, Type};
    let local = |name: &str| leads_to(tree("fields"), name, NameGround::SameFile);
    let made: Vec<String> = (0..count).map(|at| format!("f{at} = Field()")).collect();
    let text = format!(
        "\
class Field {{ def go() {{ 1 }} }}
{}
Late = Field
Later = Late
Count = count(Field)
class ByLate(Late) {{ def go() {{ 2 }} }}
class ByLater(Later) {{ def go() {{ 3 }} }}
class Door {{ def close() }}
def ask(it, one) {{ it.close(); one.close() }}
",
        made.join("\n")
    );
    Repository::default()
        .file("fields.py", "fields", &text, |file| {
            file.declare(Type, "class Field { def go() { 1 } }", "Field");
            file.declare(Method, "def go() { 1 }", "go");
            for (at, piece) in made.iter().enumerate() {
                file.declare(Constant, piece, &format!("f{at}")).result =
                    with_origin(Origin::Inferred, result_of(local("Field")).kind);
                let field = Target::Path(local("Field"));
                file.refer(ReferenceRole::Call, piece, "Field", field);
            }
            for (piece, name, value, held) in [
                ("Late = Field", "Late", "Late = Field", "Field"),
                ("Later = Late", "Later", "= Late", "Late"),
            ] {
                file.declare(Constant, piece, name).result =
                    with_origin(Origin::Inferred, TermKind::ValueOf(local(held)));
                file.refer(ReferenceRole::Value, value, held, Target::Path(local(held)));
            }
            let count = leads_to(tree("counting"), "count", NameGround::Import);
            file.declare(Constant, "Count = count(Field)", "Count")
                .result = with_origin(Origin::Inferred, result_of(count).kind);
            let field = Target::Path(local("Field"));
            file.refer(ReferenceRole::Value, "count(Field)", "Field", field);
            for (name, base, body) in [("ByLate", "Late", 2), ("ByLater", "Later", 3)] {
                let method = format!("def go() {{ {body} }}");
                let class = format!("class {name}({base}) {{ {method} }}");
                let class = file.declare(Type, &class, name);
                stands_under(class, SupertypeRole::Extends, local(base));
                file.declare(Method, &method, "go");
            }
            file.declare(Type, "class Door { def close() }", "Door");
            file.declare(Method, "def close()", "close");
            let ask = "def ask(it, one) { it.close(); one.close() }";
            file.declare(Function, ask, "ask");
            for piece in ["it.close()", "one.close()"] {
                let close = member(named(local("Field")), "close");
                file.refer(ReferenceRole::Call, piece, "close", close);
            }
        })
        .file("counting.py", "counting", COUNT, |file| {
            file.declare(Function, COUNT, "count").result =
                declared(TermKind::Builtin("int".to_owned()));
        })
        .graph()
}

const COUNT: &str = "def count(it) -> int";

#[test]
fn what_stands_below_a_type_is_the_same_however_many_variables_name_the_type() {
    for count in [1, 300] {
        let graph = fields(count);
        let below = listed(&graph, "fields.py#Field::go()");
        let lacks = graph.told("fields.py", "it.close()", "close");
        let expected = [
            "perhaps fields.py#ByLate::go()",
            "perhaps fields.py#ByLater::go()",
        ];
        assert_eq!(
            (below, lacks),
            (
                expected.map(str::to_owned).to_vec(),
                // No class below has the member either.
                told(&[], &[GapReason::MemberNotHere])
            ),
            "{count} variables"
        );
    }
}

#[test]
fn an_answer_rests_on_what_holds_a_type_whichever_question_found_that_out() {
    let last_of = |asked: &[&str]| {
        let graph = fields(1);
        let engine = graph.engine();
        let mut used = BTreeSet::new();
        for piece in asked {
            let reference = graph.reference("fields.py", piece, "close");
            used = engine.target_of(reference).unwrap().used;
        }
        used
    };
    let alone = last_of(&["one.close()"]);
    // What a variable holds may be the class as soon as this file says so.
    assert!(
        alone.contains(&Used::File(path("counting.py"))),
        "{alone:?}"
    );
    assert_eq!(last_of(&["it.close()", "one.close()"]), alone);
}
