//! Who uses a definition.

use yw_code_model::evidence::Relation;
use yw_code_model::facts::{DeclarationKind, ReferenceRole, Target};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;
use yw_code_model::reader::ReferenceId;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::support::{Graph, Repository, build, imported, member, named, path, tree, with_origin};
use crate::{Use, Uses};

const ASK: &str = "\
use a::Store as Shelf;
fn sure() { one.open() }
fn perhaps() { two.open() }
fn elsewhere() { three.open() }
fn unknown() { four.open() }
fn field() { five.open }
fn builds() { six.launch() }
";

fn at(name: &str) -> Term {
    named(imported(tree("src::a"), name))
}

/// `Store::open` and `Shop::open`, and one call for each thing that a call can be to the first.
fn world() -> Graph {
    let text = "struct Store { fn open() { 1 } open: u8 } struct Shop { fn open() { 2 } }";
    let graph = Repository::default()
        .file("src/a.rs", "src::a", text, |file| {
            let store = "struct Store { fn open() { 1 } open: u8 }";
            file.declare(DeclarationKind::Type, store, "Store");
            file.declare(DeclarationKind::Method, "fn open() { 1 }", "open");
            file.declare(DeclarationKind::Field, "open: u8", "open");
            let shop = "struct Shop { fn open() { 2 } }";
            file.declare(DeclarationKind::Type, shop, "Shop");
            file.declare(DeclarationKind::Method, "fn open() { 2 }", "open");
        })
        .file("src/ask.rs", "src::ask", ASK, |file| {
            let store = imported(tree("src::a"), "Store");
            file.import("a::Store as Shelf", Some("Shelf"), store.clone());
            for line in ASK.lines().skip(1) {
                let name = line.split_whitespace().nth(1).unwrap();
                file.declare(DeclarationKind::Function, line, name.trim_end_matches("()"));
            }
            let assumed = with_origin(Origin::Assumed, at("Store").kind);
            let missing = Term::unknown(GapReason::UnknownReceiver, None);
            let call = ReferenceRole::Call;
            file.refer(call, "one.open", "open", member(at("Store"), "open"));
            file.refer(call, "two.open", "open", member(assumed, "open"));
            file.refer(call, "three.open", "open", member(at("Shop"), "open"));
            file.refer(call, "four.open", "open", member(missing.clone(), "open"));
            let field = ReferenceRole::Field;
            file.refer(field, "five.open", "open", member(at("Store"), "open"));
            file.refer(call, "six.launch", "launch", member(missing, "launch"));
            file.refer(
                ReferenceRole::Import,
                "a::Store",
                "Store",
                Target::Path(store),
            );
        })
        .file("src/hides.rs", "src::hides", "twice!(open)", |file| {
            file.word("open")
        })
        .file("src/hides.py", "src::hides", "twice(open)", |file| {
            file.word("open")
        })
        .file("conf/app.yaml", "conf::app", "run: open", |file| {
            file.word("open")
        })
        .file("src/other.py", "src::other", "thing.open()", |file| {
            let missing = Term::unknown(GapReason::UnknownReceiver, None);
            file.refer(
                ReferenceRole::Call,
                "thing.open",
                "open",
                member(missing, "open"),
            );
        })
        .graph();
    let launch = graph.reference("src/ask.rs", "six.launch", "launch");
    let open = graph.symbol("src/a.rs#Store::open()");
    graph.bound(vec![build("linux", "1", launch, open)])
}

/// The functions that hold the places.
fn sources(graph: &Graph, uses: &[Use]) -> Vec<String> {
    uses.iter()
        .map(|one| graph.label(one.reference.source().unwrap()))
        .collect()
}

#[test]
fn each_place_of_the_name_is_a_use_a_possible_one_an_unknown_one_or_none() {
    let graph = world();
    let store = graph.symbol("src/a.rs#Store::open()");
    let uses = graph.engine().uses_of(store, None, 100).unwrap();
    assert_eq!(
        sources(&graph, &uses.proven),
        ["src/ask.rs#sure()", "src/ask.rs#builds()"]
    );
    assert_eq!(uses.proven[0].relation, Relation::Calls);
    assert_eq!(sources(&graph, &uses.possible), ["src/ask.rs#perhaps()"]);
    assert_eq!(uses.possible[0].relation, Relation::MayCall);
    let unknown: Vec<(u32, GapReason)> = uses
        .unresolved
        .iter()
        .map(|one| (one.reference.reference.site.place.line, one.gaps[0].reason))
        .collect();
    assert_eq!(unknown, [(5, GapReason::UnknownReceiver)]);
    assert_eq!(uses.hidden.files, [path("src/hides.rs")]);
    assert_eq!(uses.hidden.unread, [path("conf/app.yaml")]);
    assert_eq!(uses.next, None);

    let field = graph.symbol("src/a.rs#Store::open");
    let uses = graph.engine().uses_of(field, None, 100).unwrap();
    assert_eq!(sources(&graph, &uses.proven), ["src/ask.rs#field()"]);
    assert_eq!(uses.proven[0].relation, Relation::References);
    assert!(uses.possible.is_empty());
}

#[test]
fn parts_of_any_size_together_hold_the_uses_that_one_part_holds() {
    let graph = world();
    let store = graph.symbol("src/a.rs#Store::open()");
    let whole = graph.engine().uses_of(store, None, 100).unwrap();
    assert_eq!(whole.proven.len() + whole.possible.len(), 3);
    for most in [1, 2, 3] {
        let mut joined = Uses::default();
        let mut after: Option<ReferenceId> = None;
        loop {
            let part = graph.engine().uses_of(store, after, most).unwrap();
            joined.proven.extend(part.proven);
            joined.possible.extend(part.possible);
            joined.unresolved.extend(part.unresolved);
            joined.hidden.files.extend(part.hidden.files);
            joined.hidden.unread.extend(part.hidden.unread);
            if part.next.is_none() {
                break;
            }
            assert!(part.next > after);
            after = part.next;
        }
        assert_eq!(joined, whole, "{most}");
    }
}

fn passes(file: &mut FactsBuilder, own: &str, module: &str, name: &str) {
    file.import("import", Some(own), imported(tree(module), name))
        .exported = true;
}

#[test]
fn a_use_is_found_under_every_name_that_imports_give_on_the_way() {
    let world = Repository::default()
        .file("lib/send.ts", "lib::send", "function send() {}", |file| {
            file.declare(DeclarationKind::Function, "function send() {}", "send");
        })
        .file("lib/other.ts", "lib::other", "function send() {}", |file| {
            file.declare(DeclarationKind::Function, "function send() {}", "send");
        })
        .file("lib/index.ts", "lib", "import", |file| {
            passes(file, "dispatch", "lib::send", "send");
        })
        .file("lib/wrong.ts", "lib::wrong", "import", |file| {
            passes(file, "carry", "lib::other", "send");
        })
        .file(
            "lib/use.ts",
            "lib::use",
            "import; post(); carry()",
            |file| {
                let dispatch = imported(tree("lib"), "dispatch");
                file.import("import", Some("post"), dispatch.clone());
                file.refer(
                    ReferenceRole::Call,
                    "post()",
                    "post",
                    Target::Path(dispatch),
                );
                let carry = Target::Path(imported(tree("lib::wrong"), "carry"));
                file.refer(ReferenceRole::Call, "carry()", "carry", carry);
            },
        )
        .graph();
    let send = world.symbol("lib/send.ts#send()");
    let uses = world.engine().uses_of(send, None, 10).unwrap();
    let names: Vec<&str> = uses
        .proven
        .iter()
        .map(|one| one.reference.reference.name.as_str())
        .collect();
    assert_eq!(names, ["post"]);
    assert!(uses.possible.is_empty() && uses.unresolved.is_empty());
}

#[test]
fn a_member_of_a_type_that_the_graph_does_not_hold_is_never_a_use() {
    let text = "fn send() {} fn ask() { word.send() }";
    let graph = Repository::default()
        .file("src/a.rs", "src::a", text, |file| {
            file.declare(DeclarationKind::Function, "fn send() {}", "send");
            let word = super::support::declared(TermKind::Builtin("str".to_owned()));
            file.refer(
                ReferenceRole::Call,
                "word.send",
                "send",
                member(word, "send"),
            );
        })
        .graph();
    let send = graph.symbol("src/a.rs#send()");
    let uses = graph.engine().uses_of(send, None, 10).unwrap();
    assert!(uses.proven.is_empty() && uses.possible.is_empty());
    assert!(uses.unresolved.is_empty());
}
