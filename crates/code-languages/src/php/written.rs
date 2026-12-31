//! What single nodes of the tree say, wherever they stand.

use std::collections::HashSet;

use tree_sitter::Node;

use super::names::NameKind;
use crate::parts::source::Source;

/// One name that a `use` at the top of a file takes in.
#[derive(Debug)]
pub(super) struct Used<'t> {
    pub(super) kind: NameKind,
    /// The name it has in the file.
    pub(super) name: &'t str,
    pub(super) path: Vec<&'t str>,
    /// The last name of what is taken in.
    pub(super) node: Node<'t>,
}

/// The names that a `use` takes in, those of a group among them.
pub(super) fn used<'t>(node: Node<'t>, source: &Source<'t>) -> Vec<Used<'t>> {
    let mut before = Vec::new();
    let mut found = Vec::new();
    let own = kind_of(node, source);
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "namespace_name" => before = segments(source.text(child)),
            "namespace_use_clause" => found.extend(clause(child, &before, own, source)),
            "namespace_use_group" => {
                let mut cursor = child.walk();
                let clauses = child.named_children(&mut cursor);
                let clauses = clauses.filter(|clause| clause.kind() == "namespace_use_clause");
                found.extend(clauses.filter_map(|one| clause(one, &before, own, source)));
            }
            _ => {}
        }
    }
    found
}

fn clause<'t>(
    node: Node<'t>,
    before: &[&'t str],
    kind: Option<NameKind>,
    source: &Source<'t>,
) -> Option<Used<'t>> {
    let mut cursor = node.walk();
    let written = node
        .named_children(&mut cursor)
        .find(|child| matches!(child.kind(), "name" | "qualified_name"))?;
    let own = segments(source.text(written));
    let alias = node.child_by_field_name("alias");
    let name = alias.map_or(own.last().copied(), |alias| Some(source.text(alias)))?;
    Some(Used {
        kind: kind_of(node, source).or(kind).unwrap_or(NameKind::Class),
        name,
        path: [before, &own].concat(),
        node: last_name(written),
    })
}

fn kind_of(node: Node<'_>, source: &Source<'_>) -> Option<NameKind> {
    let word = source.text(node.child_by_field_name("type")?);
    if word.eq_ignore_ascii_case("function") {
        Some(NameKind::Function)
    } else if word.eq_ignore_ascii_case("const") {
        Some(NameKind::Constant)
    } else {
        None
    }
}

pub(super) fn segments(text: &str) -> Vec<&str> {
    text.split('\\').filter(|part| !part.is_empty()).collect()
}

/// The last name of a name with namespaces before it.
pub(super) fn last_name(node: Node<'_>) -> Node<'_> {
    let last = u32::try_from(node.named_child_count()).unwrap_or(0);
    let found = last.checked_sub(1).and_then(|last| node.named_child(last));
    found.filter(|child| child.kind() == "name").unwrap_or(node)
}

/// The name of a variable without its sign.
pub(super) fn variable<'t>(node: Node<'t>, source: &Source<'t>) -> Option<&'t str> {
    let name = source.text(node).strip_prefix('$')?;
    (node.kind() == "variable_name").then_some(name)
}

/// The variable that a place is a part of: `$x` of `$x['a']['b']`, and of `&$x`.
pub(super) fn root(node: Node<'_>) -> Node<'_> {
    let mut node = node;
    while matches!(node.kind(), "subscript_expression" | "by_ref") {
        let Some(inner) = node.named_child(0) else {
            break;
        };
        node = inner;
    }
    node
}

/// The variables that are read to find the members and the items which a target gives a value. The
/// index of an item that is the whole target is none of them: it is read before the statement gives
/// anything a value.
pub(super) fn read_by_target<'t>(target: Node<'t>, source: &Source<'t>) -> HashSet<&'t str> {
    let mut read = Vec::new();
    let mut waiting = vec![(target, false)];
    while let Some((node, is_in_list)) = waiting.pop() {
        let mut cursor = node.walk();
        let children = node.children(&mut cursor);
        let mut children = children
            .filter(|child| child.kind() != "comment")
            .peekable();
        match node.kind() {
            "member_access_expression" | "scoped_property_access_expression" => read.push(node),
            "subscript_expression" | "by_ref" => {
                let mut children = children.filter(Node::is_named);
                waiting.extend(children.next().map(|item| (item, is_in_list)));
                if is_in_list {
                    read.extend(children);
                }
            }
            "list_literal" => {
                while let Some(child) = children.next() {
                    if children.peek().is_some_and(|next| next.kind() == "=>") {
                        read.push(child);
                    } else if child.is_named() {
                        waiting.push((child, true));
                    }
                }
            }
            // Of a `foreach` the key is given a value too.
            "pair" => {
                let targets = children.filter(Node::is_named);
                waiting.extend(targets.map(|target| (target, true)));
            }
            kind if is_in_list && kind != "variable_name" => read.push(node),
            _ => {}
        }
    }
    variables_in(read, source)
}

/// The variables that some parts of the text name.
fn variables_in<'t>(mut waiting: Vec<Node<'t>>, source: &Source<'t>) -> HashSet<&'t str> {
    let mut found = HashSet::new();
    while let Some(node) = waiting.pop() {
        found.extend(variable(node, source));
        // `$x` in `A::$x` names a property.
        let property = (node.kind() == "scoped_property_access_expression")
            .then(|| node.child_by_field_name("name"))
            .flatten()
            .filter(|name| name.kind() == "variable_name");
        let mut cursor = node.walk();
        let children = node.named_children(&mut cursor);
        waiting.extend(children.filter(|child| Some(*child) != property));
    }
    found
}

/// The variable that a parameter declares, and whether what is given for it is changed with it.
pub(super) fn parameter(node: Node<'_>) -> Option<(Node<'_>, bool)> {
    let name = node.child_by_field_name("name")?;
    if name.kind() == "by_ref" {
        return Some((name.named_child(0)?, true));
    }
    let is_shared = node.child_by_field_name("reference_modifier").is_some();
    Some((name, is_shared))
}

/// A text that is written as it is: what stands between its quotes, and where that starts.
#[derive(Debug, Clone, Copy)]
pub(super) struct Literal<'t> {
    pub(super) text: &'t str,
    pub(super) start: usize,
}

/// A text of so many pieces names nothing.
const MOST_PIECES: u32 = 32;

/// The text of a literal in quotes that takes nothing in from elsewhere.
pub(super) fn literal<'t>(node: Node<'t>, source: &Source<'t>) -> Option<Literal<'t>> {
    if !matches!(node.kind(), "string" | "encapsed_string") || node.child_count() > MOST_PIECES {
        return None;
    }
    let mut cursor = node.walk();
    let is_plain = node
        .named_children(&mut cursor)
        .all(|piece| matches!(piece.kind(), "string_content" | "escape_sequence"));
    let text = source.text(node);
    let inner = text
        .strip_prefix(['\'', '"'])
        .and_then(|rest| rest.strip_suffix(['\'', '"']))?;
    is_plain.then_some(Literal {
        text: inner,
        start: node.start_byte() + 1,
    })
}

/// Whether a text could be the name of something in PHP.
pub(super) fn is_identifier(text: &str) -> bool {
    let may_start =
        |letter: char| letter.is_ascii_alphabetic() || letter == '_' || !letter.is_ascii();
    text.starts_with(may_start)
        && text
            .chars()
            .all(|letter| may_start(letter) || letter.is_ascii_digit())
}

/// The name in a call of `define` that writes it out.
pub(super) fn defined<'t>(node: Node<'t>, source: &Source<'t>) -> Option<(Node<'t>, Literal<'t>)> {
    if node.kind() != "function_call_expression" {
        return None;
    }
    let function = source.text(node.child_by_field_name("function")?);
    if !function
        .trim_start_matches('\\')
        .eq_ignore_ascii_case("define")
    {
        return None;
    }
    let first = node.child_by_field_name("arguments")?.named_child(0)?;
    let node = first.named_child(0)?;
    let name = literal(node, source)?;
    let mut parts = segments(name.text).into_iter().peekable();
    (parts.peek().is_some() && parts.all(is_identifier)).then_some((node, name))
}

/// Whether the arguments of a call are `...`, which names the function and does not call it.
pub(super) fn is_not_called(arguments: Node<'_>) -> bool {
    let first = arguments.named_child(0);
    first.is_some_and(|first| first.kind() == "variadic_placeholder")
}

/// Whether a node is a function with variables of its own.
pub(super) fn is_function(kind: &str) -> bool {
    matches!(
        kind,
        "function_definition"
            | "method_declaration"
            | "anonymous_function"
            | "arrow_function"
            | "property_hook"
    )
}

/// Whether a node takes in the text of another file, with the variables around it.
pub(super) fn is_inclusion(kind: &str) -> bool {
    matches!(
        kind,
        "include_expression"
            | "include_once_expression"
            | "require_expression"
            | "require_once_expression"
    )
}

/// Whether a function of the language gives or takes variables by names that it is told.
pub(super) fn reaches_all_variables(function: &str) -> bool {
    ["extract", "eval", "parse_str"]
        .iter()
        .any(|own| function.trim_start_matches('\\').eq_ignore_ascii_case(own))
}
