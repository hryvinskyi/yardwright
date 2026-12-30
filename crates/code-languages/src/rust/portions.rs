//! What each node is for the digests of a declaration.

use tree_sitter::Node;

use crate::parts::digests::Portion;

/// What a node is, given its field and the node above it.
pub(super) fn portion<'t>(node: Node<'t>, field: Option<&str>, above: Option<Node<'t>>) -> Portion {
    let around = above.map_or("", |above| above.kind());
    if node.is_extra() {
        return Portion::Nothing;
    }
    let kind = node.kind();
    match kind {
        "attribute_item" | "inner_attribute_item" => return Portion::Attribute,
        "," => return comma(around, above),
        _ => {}
    }
    if around == "ordered_field_declaration_list" && field == Some("type") || is_declaration(kind) {
        return Portion::Declaration;
    }
    match (field, around) {
        (Some("name"), _) if is_declaration(around) => Portion::Name,
        (Some("body"), "function_item") | (Some("value"), "const_item" | "static_item") => {
            Portion::Body
        }
        (Some("body"), "trait_item" | "impl_item" | "mod_item") => Portion::Members,
        _ if matches!(kind, "string_literal" | "raw_string_literal") => Portion::Literal,
        _ => Portion::Tokens,
    }
}

fn is_declaration(kind: &str) -> bool {
    matches!(
        kind,
        "mod_item"
            | "struct_item"
            | "union_item"
            | "enum_item"
            | "enum_variant"
            | "field_declaration"
            | "trait_item"
            | "impl_item"
            | "type_item"
            | "associated_type"
            | "const_item"
            | "static_item"
            | "function_item"
            | "function_signature_item"
            | "macro_definition"
    )
}

/// A comma says something in the tokens of a macro, and where it makes a tuple of one value.
fn comma(around: &str, above: Option<Node<'_>>) -> Portion {
    match around {
        "match_arm" => Portion::Nothing,
        "token_tree" | "token_tree_pattern" | "token_repetition" | "token_repetition_pattern" => {
            Portion::Tokens
        }
        "tuple_expression" | "tuple_type" | "tuple_pattern"
            if above.is_some_and(|above| above.named_child_count() == 1) =>
        {
            Portion::Tokens
        }
        _ => Portion::Separator,
    }
}
