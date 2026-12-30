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
        _ => Portion::Tokens,
    }
}
