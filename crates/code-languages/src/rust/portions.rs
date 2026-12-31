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
        // What a module takes in for itself is no part of what it says to others. What the names in it lead
        // to is told by their paths, which are compared without a digest.
        "use_declaration" | "extern_crate_declaration"
            if around == "declaration_list" && !is_for_others(node) =>
        {
            return Portion::Nothing;
        }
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

/// Whether a statement says itself who else sees what it takes in.
fn is_for_others(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .any(|own| own.kind() == "visibility_modifier")
}

/// Whether a node holds a single value, however many comments stand beside it.
fn holds_one(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let values = node.named_children(&mut cursor);
    values.filter(|own| !own.is_extra()).take(2).count() == 1
}

/// A comma says something in the tokens of a macro, and where it makes a tuple of one value.
fn comma(around: &str, above: Option<Node<'_>>) -> Portion {
    match around {
        "match_arm" => Portion::Nothing,
        "token_tree" | "token_tree_pattern" | "token_repetition" | "token_repetition_pattern" => {
            Portion::Tokens
        }
        "tuple_expression" | "tuple_type" | "tuple_pattern" if above.is_some_and(holds_one) => {
            Portion::Tokens
        }
        _ => Portion::Separator,
    }
}
