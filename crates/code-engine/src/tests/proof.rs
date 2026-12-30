//! Conditions of compilation: what only some builds have is proven only to what stands under them too.

use yw_code_model::facts::{DeclarationKind, NameGround, ReferenceRole, SupertypeRole, Target};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;

use super::support::{
    Repository, Told, candidate, imported, member, named, one_of, stands_under, told, tree, under,
};

/// What is put under the condition `unix`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Under {
    Nothing,
    Target,
    ItsFile,
    FileAbove,
    Reexport,
    FileOfTheReexport,
    Candidate,
    Type,
    Base,
}

/// A call of a member through a type that another module passes on. Every part of the way may stand
/// under the condition.
fn world(put: Under, reference: &[&str]) -> Told {
    let unix = |part: Under| {
        if put == part {
            under(&["unix"])
        } else {
            Vec::new()
        }
    };
    let text = "class Store { fn open() } class Leaf extends Store {}";
    let ask = "fn ask(x) { x.open() }";
    let graph = Repository::default()
        .file("src/lib.rs", "src", "", |file| {
            file.child(tree("src::pass"), unix(Under::FileOfTheReexport));
            file.child(tree("src::net"), unix(Under::FileAbove));
        })
        .file("src/net.rs", "src::net", "", |file| {
            file.child(tree("src::net::store"), unix(Under::ItsFile));
        })
        .file("src/net/store.rs", "src::net::store", text, |file| {
            file.declare(DeclarationKind::Type, "class Store { fn open() }", "Store")
                .conditions = unix(Under::Base);
            file.declare(DeclarationKind::Method, "fn open()", "open")
                .conditions = unix(Under::Target);
            let leaf = file.declare(DeclarationKind::Type, "class Leaf extends Store {}", "Leaf");
            leaf.conditions = unix(Under::Type);
            let store = imported(tree("src::net::store"), "Store");
            stands_under(leaf, SupertypeRole::Extends, store);
        })
        .file("src/pass.rs", "src::pass", "use Leaf;", |file| {
            let leaf = imported(tree("src::net::store"), "Leaf");
            let import = file.import("use Leaf;", Some("Leaf"), leaf);
            import.exported = true;
            import.conditions = unix(Under::Reexport);
        })
        .file("src/ask.rs", "src::ask", ask, |file: &mut FactsBuilder| {
            file.declare(DeclarationKind::Function, ask, "ask");
            let mut leaf = candidate(tree("src::pass"), "Leaf", NameGround::Import, 0);
            leaf.conditions = unix(Under::Candidate);
            let target: Target = member(named(one_of(vec![leaf])), "open");
            file.refer(ReferenceRole::Call, "x.open()", "open", target)
                .conditions = under(reference);
        })
        .graph();
    graph.told("src/ask.rs", "x.open()", "open")
}

#[test]
fn a_condition_anywhere_on_the_way_leaves_a_call_possible_unless_it_stands_under_it_too() {
    let target = "src/net/store.rs#Store::open()";
    let proven = told(&[&format!("proven {target}")], &[]);
    let possible = told(&[&format!("possible {target}")], &[GapReason::Conditional]);
    assert_eq!(world(Under::Nothing, &[]), proven);
    for put in [
        Under::Target,
        Under::ItsFile,
        Under::FileAbove,
        Under::Reexport,
        Under::FileOfTheReexport,
        Under::Candidate,
        Under::Type,
        Under::Base,
    ] {
        assert_eq!(world(put, &[]), possible, "{put:?}");
        assert_eq!(world(put, &["unix"]), proven, "{put:?} on both sides");
    }
    assert_eq!(world(Under::Target, &["windows"]), possible);
}

#[test]
fn a_reference_in_a_file_that_is_conditional_stands_under_the_condition_of_the_file() {
    let text = "fn send() {} fn ask() { send() }";
    let graph = Repository::default()
        .file("src/lib.rs", "src", "", |file| {
            file.child(tree("src::net"), under(&["unix"]));
        })
        .file("src/net.rs", "src::net", text, |file| {
            file.declare(DeclarationKind::Function, "fn send() {}", "send");
            let own = candidate(tree("src::net"), "send", NameGround::SameFile, 0);
            let target = Target::Path(one_of(vec![own]));
            file.refer(ReferenceRole::Call, "{ send() }", "send", target);
        })
        .graph();
    assert_eq!(
        graph.told("src/net.rs", "{ send() }", "send"),
        told(&["proven src/net.rs#send()"], &[])
    );
}
