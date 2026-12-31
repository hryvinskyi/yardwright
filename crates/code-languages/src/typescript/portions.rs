//! What each node is for the digests of a declaration.

use std::collections::HashMap;

use tree_sitter::Node;

use super::written::is_function;
use crate::parts::digests::Portion;

/// What the reading found of nodes whose kind alone does not tell what they are.
pub(super) type Marked = HashMap<usize, Portion>;

/// What a node is, given its field and the node above it.
pub(super) fn portion(
    node: Node<'_>,
    field: Option<&str>,
    above: Option<Node<'_>>,
    marked: &Marked,
) -> Portion {
    if let Some(own) = marked.get(&node.id()) {
        return *own;
    }
    let around = above.map_or("", |above| above.kind());
    match node.kind() {
        // It is a statement itself, or it parts the head of a loop.
        ";" if matches!(around, "empty_statement" | "for_statement") => Portion::Tokens,
        "comment" | "html_comment" | ";" => Portion::Nothing,
        // It stands before what it decorates, with these words between them.
        "decorator" if matches!(around, "class_body" | "export_statement") => Portion::Attribute,
        "export" | "default" if around == "export_statement" => Portion::Nothing,
        "," => Portion::Separator,
        "string" | "regex" => Portion::Literal,
        _ if field == Some("body") && is_function(around) => Portion::Body,
        kind if may_end_a_line(kind) || is_member_of_type(kind, around) => Portion::Whole,
        _ => Portion::Tokens,
    }
}

/// Whether the end of a line may stand for the `;` behind a node of this kind. Where one ends and
/// the next one begins is then told by no token.
fn may_end_a_line(kind: &str) -> bool {
    matches!(
        kind,
        "expression_statement"
            | "lexical_declaration"
            | "variable_declaration"
            | "return_statement"
            | "throw_statement"
            | "break_statement"
            | "continue_statement"
            | "debugger_statement"
            | "do_statement"
    )
}

/// Whether a node is a member of a type that is written out, which ends with a line just so.
fn is_member_of_type(kind: &str, around: &str) -> bool {
    matches!(around, "object_type" | "interface_body")
        && matches!(
            kind,
            "property_signature"
                | "method_signature"
                | "call_signature"
                | "construct_signature"
                | "index_signature"
        )
}
