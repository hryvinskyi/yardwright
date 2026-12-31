use tree_sitter::{Node, Parser};
use yw_code_model::gaps::StopReason;
use yw_code_model::reader::Budget;

use super::{Digested, Portion, digests};

struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

/// A small reading of Rust: functions and modules are declarations.
fn portion(node: Node<'_>, field: Option<&str>, above: Option<Node<'_>>) -> Portion {
    let above = above.map_or("", |above| above.kind());
    match (node.kind(), field) {
        ("function_item" | "mod_item", _) => Portion::Declaration,
        (_, Some("name")) if matches!(above, "function_item" | "mod_item") => Portion::Name,
        ("block", Some("body")) => Portion::Body,
        ("declaration_list", _) => Portion::Members,
        ("attribute_item", _) => Portion::Attribute,
        ("string_literal", _) => Portion::Literal,
        ("line_comment", _) => Portion::Nothing,
        (",", _) => Portion::Separator,
        _ => Portion::Tokens,
    }
}

/// The digests of the first declaration of a text.
fn first(text: &str) -> Digested {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .unwrap();
    let tree = parser.parse(text, None).unwrap();
    let root = tree.root_node();
    let found = digests(root, text, &portion, &Unlimited).unwrap();
    let mut cursor = root.walk();
    let node = root
        .children(&mut cursor)
        .find(|node| found.contains_key(&node.id()))
        .expect("a declaration");
    found[&node.id()]
}

#[test]
fn a_digest_changes_with_what_is_said_and_not_with_how_it_is_written() {
    // What stays the same of `fn a(x: u8) { b("c d", x) }`: its signature, its body.
    let base = "fn a(x: u8) { b(\"c d\", x) }";
    let cases = [
        (
            "spacing",
            "fn  a( x:u8 )\n{\n    b(\"c d\",x)\n}",
            true,
            true,
        ),
        (
            "a comment",
            "fn a(x: u8) { // why\n b(\"c d\", x) }",
            true,
            true,
        ),
        (
            "a comma before a closing bracket",
            "fn a(\n    x: u8,\n) { b(\n\"c d\",\n x,\n) }",
            true,
            true,
        ),
        (
            "its own name",
            "fn other(x: u8) { b(\"c d\", x) }",
            true,
            true,
        ),
        (
            "the inside of a literal",
            "fn a(x: u8) { b(\"c  d\", x) }",
            true,
            false,
        ),
        (
            "the edge of a literal",
            "fn a(x: u8) { b(\" c d\", x) }",
            true,
            false,
        ),
        ("another call", "fn a(x: u8) { e(\"c d\", x) }", true, false),
        ("a parameter", "fn a(x: u16) { b(\"c d\", x) }", false, true),
        (
            "a result",
            "fn a(x: u8) -> u8 { b(\"c d\", x) }",
            false,
            true,
        ),
        (
            "an attribute",
            "#[c] fn a(x: u8) { b(\"c d\", x) }",
            false,
            true,
        ),
        (
            "tokens drawn together",
            "fn a(xu: u8) { b(\"c d\", x) }",
            false,
            true,
        ),
    ];
    let expected = first(base);
    for (what, text, signature, body) in cases {
        let told = first(text);
        assert_eq!(
            told.signature == expected.signature,
            signature,
            "{what}: signature"
        );
        assert_eq!(told.body == expected.body, body, "{what}: body");
    }
}

#[test]
fn a_declaration_inside_a_body_belongs_to_it_and_a_member_does_not() {
    let within = first("fn a() { fn b() { c() } }");
    for (text, same) in [
        ("fn a() { fn b() {  c() } }", true),
        ("fn a() { fn b() { d() } }", false),
        ("fn a() { fn e() { c() } }", false),
        ("fn a() { #[f] fn b() { c() } }", false),
    ] {
        assert_eq!(first(text).body == within.body, same, "{text}");
    }
    let module = first("mod m { fn b() { c() } }");
    assert_eq!(module, first("mod m { fn b() { d() } fn e() {} }"));
    assert_ne!(module, first("#[f] mod m { fn b() { c() } }"));
    // What stands among the members and is none is told by nothing else than what holds it.
    let nameless = first("mod m { go!(a); const E: u8 = { fn b() { c() } 1 }; }");
    for (text, same) in [
        (
            "mod m { fn e() {} go!( a ); // why\n const E: u8 = { fn b() { c() } 1 }; }",
            true,
        ),
        (
            "mod m { go!(d); const E: u8 = { fn b() { c() } 1 }; }",
            false,
        ),
        (
            "mod m { #[f] go!(a); const E: u8 = { fn b() { c() } 1 }; }",
            false,
        ),
        // A declaration that stands in it is still told by itself.
        (
            "mod m { go!(a); const E: u8 = { fn b() { d() } 1 }; }",
            true,
        ),
    ] {
        assert_eq!(first(text).signature == nameless.signature, same, "{text}");
    }
}

#[test]
fn the_tokens_of_a_body_are_counted_with_those_of_what_stands_in_it() {
    for (text, tokens) in [
        ("fn a() {}", 2),
        ("fn a(x: u8) { \"b c\" }", 3),
        ("fn a() { d(1, 2,) }", 8),
        ("fn a() { fn b() { c() } }", 11),
        ("mod m { fn b() { c() } }", 0),
    ] {
        assert_eq!(first(text).tokens, tokens, "{text}");
    }
}
