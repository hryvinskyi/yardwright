//! The value that a name of another file stands for when it is read and not called.

use yw_code_model::facts::{DeclarationKind, NamePath};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Term, TermKind};

use super::support::{
    Repository, Told, caller, declared, imported, member, named, package_module, result_of, told,
    tree, under,
};

const STORE: &str =
    "class Store { open() { 1 } } function make() { 2 }const shelf = { open() { 3 } };
";
const VALUES: &str = "\
const stated = 1;
const made = 2;
const left = 3;
const right = 4;
const tested = 5;
const far = 6;
";

fn store(name: &str) -> NamePath {
    imported(tree("src::store"), name)
}

fn value(name: &str) -> NamePath {
    imported(tree("src::values"), name)
}

fn value_of(path: NamePath) -> Term {
    declared(TermKind::ValueOf(path))
}

fn declare_store(file: &mut FactsBuilder) {
    use DeclarationKind::{Function, Method, Type};
    file.declare(Type, "class Store { open() { 1 } }", "Store");
    file.declare(Method, "open() { 1 }", "open");
    file.declare(Type, "const shelf = { open() { 3 } }", "shelf");
    file.declare(Method, "open() { 3 }", "open").on_type = true;
    file.declare(Function, "function make() { 2 }", "make")
        .result = named(store("Store"));
}

fn declare_values(file: &mut FactsBuilder) {
    let outside = imported(package_module("far", ""), "client");
    for (piece, name, stated) in [
        ("const stated = 1", "stated", named(store("Store"))),
        ("const made = 2", "made", result_of(store("make"))),
        ("const left = 3", "left", value_of(value("right"))),
        ("const right = 4", "right", value_of(value("left"))),
        ("const tested = 5", "tested", named(store("Store"))),
        ("const far = 6", "far", value_of(outside)),
    ] {
        let constant = file.declare(DeclarationKind::Constant, piece, name);
        constant.result = stated;
        if name == "tested" {
            constant.conditions = under(&["test"]);
        }
    }
}

/// Where `open` leads on what a name of another file stands for.
fn opened_on(path: NamePath) -> Told {
    let ask = "function ask() { it.open(); }";
    Repository::default()
        .file("src/store.ts", "src::store", STORE, declare_store)
        .file("src/values.ts", "src::values", VALUES, declare_values)
        .file("src/ask.ts", "src::ask", ask, |file| {
            caller(file, ask, "ask", "open", member(value_of(path), "open"));
        })
        .graph()
        .told("src/ask.ts", ask, "open")
}

#[test]
fn a_name_that_is_read_stands_for_the_type_that_its_declaration_states() {
    let open = "src/store.ts#Store::open()";
    let proven = format!("proven {open}");
    let possible = format!("possible {open}");
    for (path, expected) in [
        (value("stated"), told(&[&proven], &[])),
        // Its type is the result of a function of a third file.
        (value("made"), told(&[&proven], &[])),
        (
            value("tested"),
            told(&[&possible], &[GapReason::Conditional]),
        ),
        (value("left"), told(&[], &[GapReason::TypeCycle])),
        (value("far"), told(&[], &[GapReason::ExternalPackage])),
        (value("gone"), told(&[], &[GapReason::UnresolvedName])),
        // A type stands for itself, with its own members.
        (
            store("shelf"),
            told(&["proven src/store.ts#shelf::open()"], &[]),
        ),
        // A function stands for itself and not for what it gives.
        (store("make"), told(&[], &[GapReason::UnresolvedName])),
    ] {
        assert_eq!(opened_on(path.clone()), expected, "{}", path.written);
    }
}
