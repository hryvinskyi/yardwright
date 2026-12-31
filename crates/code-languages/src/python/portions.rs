//! What each node is for the digests of a declaration.

use std::collections::HashSet;

use tree_sitter::Node;
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::facts::{Declaration, DeclarationKind};

use super::written::{does_nothing, is_text_alone};
use crate::parts::digests::{Digested, Portion};

/// The nodes that only the reading of the facts knows for what they are.
#[derive(Debug, Default)]
pub(super) struct Marks {
    /// The statements that declare a variable or an attribute.
    pub(super) declarations: HashSet<usize>,
    /// The names of those.
    pub(super) names: HashSet<usize>,
    /// What those are given.
    pub(super) bodies: HashSet<usize>,
    /// The blocks that hold the members of a class.
    pub(super) members: HashSet<usize>,
}

/// What a node is, given its field and the node above it.
pub(super) fn portion(
    node: Node<'_>,
    field: Option<&str>,
    above: Option<Node<'_>>,
    marks: &Marks,
) -> Portion {
    let around = above.map_or("", |above| above.kind());
    let id = node.id();
    match (node.kind(), field) {
        // A comment, and what stands between the parts of a program.
        ("comment" | ";", _) => Portion::Nothing,
        // The text by which a class or a function is described is there for whoever reads the code.
        ("expression_statement", _) if is_text_alone(node) => Portion::Nothing,
        // Among the members of a class this only says that no other one comes.
        ("pass_statement" | "expression_statement", _)
            if above.is_some_and(|above| marks.members.contains(&above.id()))
                && does_nothing(node) =>
        {
            Portion::Nothing
        }
        (",", _) => Portion::Separator,
        ("string", _) => Portion::Literal,
        ("identifier", Some("name"))
            if matches!(around, "function_definition" | "class_definition") =>
        {
            Portion::Name
        }
        _ if marks.names.contains(&id) => Portion::Name,
        // A definition is told with what decorates it.
        ("decorated_definition", _) => Portion::Declaration,
        ("function_definition" | "class_definition", _) if around != "decorated_definition" => {
            Portion::Declaration
        }
        _ if marks.declarations.contains(&id) => Portion::Declaration,
        ("decorator", _) => Portion::Attribute,
        ("block", Some("body")) if around == "function_definition" => Portion::Body,
        ("block", Some("body")) if around == "class_definition" => Portion::Members,
        _ if marks.bodies.contains(&id) => Portion::Body,
        _ => Portion::Tokens,
    }
}

/// The digests of a declaration that several nodes make up, as a property with its setter.
pub(super) fn together(mut found: impl Iterator<Item = Digested>) -> Option<Digested> {
    let first = found.next()?;
    let joined = |one: Digest, other: Digest| {
        let mut digester = Digester::new();
        digester.part(one.as_bytes());
        digester.part(other.as_bytes());
        digester.finish()
    };
    Some(found.fold(first, |all, more| Digested {
        signature: joined(all.signature, more.signature),
        body: joined(all.body, more.body),
        tokens: all.tokens.saturating_add(more.tokens),
    }))
}

/// The digests of a function with the blocks that its statements stand in. Indentation is a part of
/// the program, and no token tells of it.
pub(super) fn shaped(
    found: Digested,
    declaration: &Declaration,
    shape: &[(usize, u32)],
) -> Digested {
    let is_run = matches!(
        declaration.kind,
        DeclarationKind::Function | DeclarationKind::Method | DeclarationKind::Field
    );
    if !is_run {
        return found;
    }
    let at = |offset: u32| {
        let offset = usize::try_from(offset).unwrap_or(usize::MAX);
        shape.partition_point(|(start, _)| *start < offset)
    };
    let extent = declaration.extent;
    let inside = shape.get(at(extent.start)..at(extent.end));
    let inside = inside.unwrap_or_default();
    let base = inside.first().map_or(0, |(_, depth)| *depth);
    let mut digester = Digester::new();
    digester.part(found.body.as_bytes());
    let depths: Vec<u8> = inside
        .iter()
        .flat_map(|(_, depth)| depth.saturating_sub(base).to_le_bytes())
        .collect();
    digester.part(&depths);
    Digested {
        body: digester.finish(),
        ..found
    }
}
