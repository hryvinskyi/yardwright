//! What a use of a name is to what the name means, and what can be put in the place of that.

use yw_code_model::evidence::Relation;
use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole, Target,
};
use yw_code_model::fakes::leads_to;
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::Term;

use super::support::{Graph, Repository, label_of, namespace, stands_under, tree};

#[test]
fn a_macro_is_named_where_it_is_expanded_and_nothing_is_called_there() {
    let text = "macro twice {} fn send() {} fn ask() { twice!(); send(); }";
    let own = |name: &str| Target::Path(leads_to(tree("src"), name, NameGround::SameFile));
    let graph = Repository::default()
        .file("src/lib.rs", "src", text, |file| {
            file.declare(DeclarationKind::Function, "macro twice {}", "twice")
                .result = Term::unknown(GapReason::MacroCall, None);
            file.declare(DeclarationKind::Function, "fn send() {}", "send");
            let ask = "fn ask() { twice!(); send(); }";
            file.declare(DeclarationKind::Function, ask, "ask");
            file.refer(ReferenceRole::Macro, "twice!", "twice", own("twice"));
            file.refer(ReferenceRole::Call, " send();", "send", own("send"));
        })
        .graph();
    let relation = |name: &str| {
        let symbol = graph.symbol(&format!("src/lib.rs#{name}()"));
        let uses = graph.engine().uses_of(symbol, None, 10).unwrap();
        let proven = uses.proven.iter();
        proven.map(|one| one.relation).collect::<Vec<_>>()
    };
    assert_eq!(relation("twice"), [Relation::References]);
    assert_eq!(relation("send"), [Relation::Calls]);
}

const CLASSES: &str = "\
interface Finder { fn find(); }
class Base implements Finder { fn find() { 1 } fn open() { 2 } fn make() { 3 } }
class Under extends Base { fn find() { 4 } fn open() { 5 } fn make() { 6 } }
class Last { }
class Beyond extends Last { }
";

fn replacements(graph: &Graph, symbol: &str) -> Vec<String> {
    let symbol = graph.symbol(&format!("a.php#{symbol}"));
    let all = graph.engine().implementations_of(symbol).unwrap();
    all.iter().map(|one| label_of(&one.declaration)).collect()
}

#[test]
fn only_what_is_replaceable_has_replacements_and_a_contract_always_has_its_implementations() {
    use DeclarationKind::{Interface, Method, Type};
    use SupertypeRole::{Extends, Implements};
    let own = |name: &str| -> NamePath { leads_to(namespace("Acme"), name, NameGround::SameFile) };
    let line = |start: &str| {
        let mut lines = CLASSES.lines();
        lines.find(|line| line.starts_with(start)).unwrap()
    };
    let graph = Repository::default()
        .file("a.php", "Acme", CLASSES, |file| {
            file.declare(Interface, line("interface Finder"), "Finder")
                .replaceable = false;
            file.declare(Method, "fn find();", "find").replaceable = false;
            let base = file.declare(Type, line("class Base"), "Base");
            stands_under(base, Implements, own("Finder"));
            file.declare(Method, "fn find() { 1 }", "find").replaceable = false;
            file.declare(Method, "fn open() { 2 }", "open");
            file.declare(Method, "fn make() { 3 }", "make").replaceable = false;
            let under = file.declare(Type, line("class Under"), "Under");
            stands_under(under, Extends, own("Base"));
            file.declare(Method, "fn find() { 4 }", "find");
            file.declare(Method, "fn open() { 5 }", "open");
            file.declare(Method, "fn make() { 6 }", "make");
            file.declare(Type, line("class Last"), "Last").replaceable = false;
            let beyond = file.declare(Type, line("class Beyond"), "Beyond");
            stands_under(beyond, Extends, own("Last"));
        })
        .graph();
    for (symbol, expected) in [
        ("Base::open()", &["a.php#Under::open()"][..]),
        ("Base::make()", &[]),
        ("Base", &["a.php#Under"]),
        ("Last", &[]),
        (
            "Finder::find()",
            &["a.php#Base::find()", "a.php#Under::find()"],
        ),
        ("Finder", &["a.php#Base", "a.php#Under"]),
    ] {
        assert_eq!(replacements(&graph, symbol), expected, "{symbol}");
    }
}
