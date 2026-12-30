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
    match node.kind() {
        "comment" | "html_comment" | ";" => Portion::Nothing,
        "," => Portion::Separator,
        "string" | "regex" => Portion::Literal,
        _ if field == Some("body") && above.is_some_and(|above| is_function(above.kind())) => {
            Portion::Body
        }
        _ => Portion::Tokens,
    }
}
