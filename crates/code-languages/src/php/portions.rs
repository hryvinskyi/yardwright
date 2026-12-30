//! What each node is for the digests of a declaration.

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
        // A comment, and what stands between the parts of a program.
        ("comment" | "php_tag" | "?>" | ";", _, _) => Portion::Nothing,
        (",", _, _) => Portion::Separator,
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
        _ if is_declaration(kind) => Portion::Declaration,
        _ => Portion::Tokens,
    }
}

/// Whether a node is what a constant is given: all but its name, which stands first.
fn is_value(node: Node<'_>, above: Option<Node<'_>>) -> bool {
    above.is_some_and(|above| above.start_byte() != node.start_byte())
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
