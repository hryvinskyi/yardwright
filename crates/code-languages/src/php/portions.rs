//! What each node is for the digests of a declaration.

use std::iter::successors;

use tree_sitter::Node;

use super::written::defined;
use crate::parts::digests::Portion;
use crate::parts::source::Source;

/// What a node is, given its field and the node above it.
pub(super) fn portion<'t>(
    node: Node<'t>,
    field: Option<&str>,
    above: Option<Node<'t>>,
    source: &Source<'t>,
) -> Portion {
    let around = above.map_or("", |above| above.kind());
    let kind = node.kind();
    match (kind, field, around) {
        ("comment", _, _) => Portion::Nothing,
        // `<?=` writes what follows it, and the other ones only begin a part of the program.
        ("php_tag", _, _) if source.text(node) != "<?=" => Portion::Nothing,
        (";", _, _) if says_nothing_is_done(node, above) => Portion::Tokens,
        // A declaration ends with it whatever stands behind that.
        (";", _, _) if is_declaration(around) => Portion::Nothing,
        // What follows could go on with what was written before, as `[`, `(` and an operator do, or
        // belong to a word that may stand alone, as `yield` does. Where a block closes nothing does.
        // `?>` ends a statement too, with a `;` before it or without one.
        ("," | ";" | "php_end_tag", _, _) => Portion::Separator,
        ("string" | "string_content" | "nowdoc_string" | "text", _, _) => Portion::Literal,
        ("name", Some("name"), _) if is_declaration(around) => Portion::Name,
        ("compound_statement", Some("body"), "function_definition" | "method_declaration")
        | ("property_hook_list", _, "property_declaration")
        | (_, Some("default_value"), "property_element")
        | (_, Some("value"), "enum_case") => Portion::Body,
        ("declaration_list" | "enum_declaration_list", _, _) => Portion::Members,
        ("arguments", _, "function_call_expression")
            if above.is_some_and(|above| defined(above, source).is_some()) =>
        {
            Portion::Body
        }
        ("function_call_expression", _, _) if defined(node, source).is_some() => {
            Portion::Declaration
        }
        (_, None, "const_element") if is_value(node, above) => Portion::Body,
        // It changes a method that is told elsewhere, and no declaration is there to hold that.
        ("use_as_clause", _, _) if !gives_a_name(node) => Portion::Tokens,
        _ if is_declaration(kind) => Portion::Declaration,
        _ => Portion::Tokens,
    }
}

/// Whether a `;` says by itself that nothing is done: as a statement, in the place of the body of a
/// loop, or between the parts of the head of one, each of which may be left out.
fn says_nothing_is_done(mark: Node<'_>, above: Option<Node<'_>>) -> bool {
    match above.map(|above| above.kind()) {
        Some("for_statement" | "foreach_statement") => {
            let before = successors(mark.prev_sibling(), Node::prev_sibling);
            let mut before = before.skip_while(|before| before.kind() == "comment");
            before
                .next()
                .is_none_or(|before| !matches!(before.kind(), "endfor" | "endforeach"))
        }
        Some("empty_statement") => true,
        _ => false,
    }
}

/// Whether a node is what a constant is given: all but its name, which stands first.
fn is_value(node: Node<'_>, above: Option<Node<'_>>) -> bool {
    above.is_some_and(|above| above.start_byte() != node.start_byte())
}

/// Whether a clause that takes a method over gives it a name of its own, which stands behind that of
/// the method.
fn gives_a_name(clause: Node<'_>) -> bool {
    let mut cursor = clause.walk();
    let mut parts = clause.named_children(&mut cursor).skip(1);
    parts.any(|part| part.kind() == "name")
}

fn is_declaration(kind: &str) -> bool {
    matches!(
        kind,
        "function_definition"
            | "method_declaration"
            | "class_declaration"
            | "interface_declaration"
            | "trait_declaration"
            | "enum_declaration"
            | "anonymous_class"
            | "property_declaration"
            | "const_declaration"
            | "enum_case"
            | "property_promotion_parameter"
            | "use_as_clause"
    )
}
