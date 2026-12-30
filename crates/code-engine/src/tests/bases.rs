//! Which of several base classes a member is of, and under which names a type is implemented.

use yw_code_model::facts::{DeclarationKind, ReferenceRole, SupertypeRole};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Term, TermKind};

use super::support::{
    Repository, Told, declared, imported, member, named, stands_under, told, tree,
};

/// Classes with their bases and their methods, in the order in which they are written.
type Classes<'c> = &'c [(&'c str, &'c [&'c str], &'c [&'c str])];

/// Where `it.go()` leads for an object of one of these classes.
fn gone(classes: Classes<'_>, of: &str) -> Told {
    let text: String = classes
        .iter()
        .map(|(own, _, methods)| {
            let methods: String = methods
                .iter()
                .map(|name| format!("{name}_{own}; "))
                .collect();
            format!("class_{own} {{ {methods}}}\n")
        })
        .collect();
    Repository::default()
        .file("order.py", "order", &text, |file| {
            for (own, bases, methods) in classes {
                let line = text
                    .lines()
                    .find(|line| line.starts_with(&format!("class_{own} ")))
                    .unwrap();
                let marked = format!("class_{own}");
                let class = file.declare(DeclarationKind::Type, line, &marked);
                (*own).clone_into(&mut class.name);
                for base in *bases {
                    let base = imported(tree("order"), base);
                    stands_under(class, SupertypeRole::Extends, base);
                }
                for name in *methods {
                    let marked = format!("{name}_{own}");
                    let method = file.declare(DeclarationKind::Method, &marked, &marked);
                    (*name).clone_into(&mut method.name);
                }
            }
        })
        .file("ask.py", "ask", "it.go()", |file| {
            let it = named(imported(tree("order"), of));
            file.refer(ReferenceRole::Call, "it.go()", "go", member(it, "go"));
        })
        .graph()
        .told("ask.py", "it.go()", "go")
}

#[test]
fn python_looks_through_several_bases_in_the_order_of_its_linearization() {
    let proven = |of: &str| told(&[&format!("proven order.py#{of}::go()")], &[]);
    // A base that two others share comes behind both of them.
    let shared: Classes<'_> = &[
        ("Base", &[], &["go"]),
        ("Left", &["Base"], &[]),
        ("Right", &["Base"], &["go"]),
        ("Both", &["Left", "Right"], &[]),
    ];
    assert_eq!(gone(shared, "Both"), proven("Right"));
    // The first of two that share nothing goes with all that stands above it.
    let apart: Classes<'_> = &[
        ("Base", &[], &["go"]),
        ("Left", &["Base"], &[]),
        ("Right", &[], &["go"]),
        ("Both", &["Left", "Right"], &[]),
    ];
    assert_eq!(gone(apart, "Both"), proven("Base"));
}

#[test]
fn bases_that_have_no_order_prove_nothing() {
    let torn: Classes<'_> = &[
        ("One", &[], &["go"]),
        ("Two", &[], &[]),
        ("Left", &["One", "Two"], &[]),
        ("Right", &["Two", "One"], &[]),
        ("Both", &["Left", "Right"], &[]),
    ];
    assert_eq!(
        gone(torn, "Both"),
        told(
            &["possible order.py#One::go()"],
            &[GapReason::SeveralTargets]
        )
    );
}

#[test]
fn a_base_that_is_not_here_may_come_before_the_others() {
    let far: Classes<'_> = &[("Right", &[], &["go"]), ("Both", &["Gone", "Right"], &[])];
    assert_eq!(
        gone(far, "Both"),
        told(
            &["possible order.py#Right::go()"],
            &[GapReason::UnresolvedName]
        )
    );
}

const ITEMS: &str = "\
struct Item;
type Thing = Item;
type Other = Far;
struct Far;
impl Thing { fn extra() { 1 } fn same() { 2 } }
impl Go for Item { fn same() { 3 } }
impl Go for Thing { fn go() { 4 } }
trait Go { fn go() { 5 } fn same() { 6 } fn late() { 7 } }
";

fn an_item() -> Term {
    named(imported(tree("src::item"), "Item"))
}

/// Where a member of an `Item`, or of a value of it, leads that blocks give it under other names.
fn of_item(block: &str, passed_on: &[(&str, &str)], receiver: Term, name: &str) -> Told {
    let line = |start: &str| ITEMS.lines().find(|line| line.starts_with(start)).unwrap();
    let local = |name: &str| imported(tree("src::item"), name);
    let ask = format!("it.{name}()");
    let passing: String = passed_on
        .iter()
        .map(|(own, of)| format!("use {of} as {own}; "))
        .collect();
    let given = format!("impl {block} {{ fn extra() {{}} }}");
    let base = Repository::default()
        .file("src/item.rs", "src::item", ITEMS, |file| {
            use DeclarationKind::{Alias, Implementation, Method, Trait, Type};
            file.declare(Type, line("struct Item"), "Item");
            file.declare(Alias, line("type Thing"), "Thing").result = named(local("Item"));
            file.declare(Alias, line("type Other"), "Other").result = named(local("Far"));
            file.declare(Type, line("struct Far"), "Far");
            if block == "alias" {
                file.declare(Implementation, line("impl Thing"), "Thing")
                    .target = Some(local("Thing"));
                file.declare(Method, "fn extra() { 1 }", "extra");
                file.declare(Method, "fn same() { 2 }", "same");
                for (start, own) in [("impl Go for Item", "Item"), ("impl Go for Thing", "Thing")] {
                    let block = file.declare(Implementation, line(start), own);
                    block.target = Some(local(own));
                    block.contract = Some(local("Go"));
                }
                file.declare(Method, "fn same() { 3 }", "same");
                file.declare(Method, "fn go() { 4 }", "go");
            }
            file.declare(Trait, line("trait Go"), "Go");
            file.declare(Method, "fn go() { 5 }", "go");
            file.declare(Method, "fn same() { 6 }", "same");
            file.declare(Method, "fn late() { 7 }", "late");
        })
        .file("src/api.rs", "src::api", &passing, |file| {
            for (own, of) in passed_on {
                let from = if *of == "Item" {
                    "src::item"
                } else {
                    "src::api"
                };
                let piece = format!("use {of} as {own}; ");
                file.import(&piece, Some(own), imported(tree(from), of))
                    .exported = true;
            }
        })
        .file("src/ask.rs", "src::ask", &ask, |file| {
            file.refer(ReferenceRole::Call, &ask, name, member(receiver, name));
        });
    let whole = if block == "alias" {
        base
    } else {
        base.file("src/given.rs", "src::given", &given, |file| {
            file.declare(DeclarationKind::Implementation, &given, block)
                .target = Some(imported(tree("src::api"), block));
            file.declare(DeclarationKind::Method, "fn extra() {}", "extra");
        })
    };
    whole.graph().told("src/ask.rs", &ask, name)
}

#[test]
fn a_block_gives_its_members_to_the_type_whatever_the_name_it_calls_it_by() {
    let extra = |of: &str| told(&[&format!("proven src/given.rs#{of}::extra()")], &[]);
    // A module passes the type on under a name, and another name is made of that.
    let twice = [("Second", "Item"), ("Third", "Second")];
    let on_a_value = |block: &str| of_item(block, &twice, an_item(), "extra");
    assert_eq!(on_a_value("Second"), extra("Second"));
    assert_eq!(on_a_value("Third"), extra("Third"));
    let path = declared(TermKind::Class(Box::new(an_item())));
    for (receiver, name, expected) in [
        (an_item(), "extra", "proven src/item.rs#Thing::extra()"),
        // For a path through the type, what the type has of its own stands before what it fulfils.
        (path, "same", "proven src/item.rs#Thing::same()"),
        (an_item(), "go", "proven src/item.rs#<Thing as Go>::go()"),
        (an_item(), "late", "proven src/item.rs#Go::late()"),
    ] {
        assert_eq!(
            of_item("alias", &[], receiver, name),
            told(&[expected], &[]),
            "{name}"
        );
    }
}
