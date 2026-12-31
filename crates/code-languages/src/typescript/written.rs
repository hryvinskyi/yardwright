//! What single nodes of the tree say, wherever they stand.

use tree_sitter::Node;

use crate::parts::source::Source;

/// A text that is written as it is: what stands between its quotes, and where that starts.
#[derive(Debug, Clone, Copy)]
pub(super) struct Literal<'t> {
    pub(super) text: &'t str,
    pub(super) start: usize,
}

/// A value that is the same in every run, by which the variants of a type are told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fixed<'t> {
    Text(&'t str),
    Number(&'t str),
    True,
    False,
    Null,
}

/// What a constant is given that makes it more than a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Holds {
    Function,
    Class,
    Object,
}

/// The text of a literal in quotes, when it is written without anything that stands for something
/// else.
pub(super) fn literal<'t>(node: Node<'t>, source: &Source<'t>) -> Option<Literal<'t>> {
    if node.kind() != "string" || node.named_child_count() > 1 {
        return None;
    }
    if node
        .named_child(0)
        .is_some_and(|inner| inner.kind() != "string_fragment")
    {
        return None;
    }
    let text = source.text(node);
    let inner = text
        .strip_prefix(['\'', '"'])
        .and_then(|rest| rest.strip_suffix(['\'', '"']))?;
    Some(Literal {
        text: inner,
        start: node.start_byte() + 1,
    })
}

/// A name that may be written in quotes, as in `import { 'a b' as c }`.
pub(super) fn plain<'t>(node: Node<'t>, source: &Source<'t>) -> &'t str {
    literal(node, source).map_or_else(|| source.text(node), |own| own.text)
}

/// The children that have a name, without comments.
pub(super) fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let all = node.named_children(&mut cursor);
    all.filter(|child| !is_comment(*child)).collect()
}

/// The first child that has a name and is no comment.
pub(super) fn first_child(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|child| !is_comment(*child))
}

/// A comment may stand between any two parts of a program, and changes nothing about them.
fn is_comment(node: Node<'_>) -> bool {
    matches!(node.kind(), "comment" | "html_comment")
}

/// The child of a node itself in a field. Of names with others before them in a type the grammar
/// gives the fields to all that stands around them too, so that asking the node answers for the
/// innermost one.
pub(super) fn own_child<'t>(node: Node<'t>, field: &str) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    node.children_by_field_name(field, &mut cursor).next()
}

/// Whether a node that is written like an expression is none: it stands in a type or is a decorator.
/// The grammar has rules of its own for these, to which it gives the names of those for expressions.
pub(super) fn is_no_expression(node: Node<'_>) -> bool {
    node.grammar_id() != node.kind_id()
}

/// The first child of one of these kinds.
pub(super) fn child_of<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|child| kinds.contains(&child.kind()))
}

pub(super) fn fixed<'t>(node: Node<'t>, source: &Source<'t>) -> Option<Fixed<'t>> {
    match node.kind() {
        "string" => literal(node, source).map(|own| Fixed::Text(own.text)),
        "number" => Some(Fixed::Number(source.text(node))),
        "true" => Some(Fixed::True),
        "false" => Some(Fixed::False),
        "null" | "undefined" => Some(Fixed::Null),
        _ => None,
    }
}

/// The name of a member, and the node that it stands in; none when the program makes it.
pub(super) fn member_name<'t>(node: Node<'t>, source: &Source<'t>) -> Option<Literal<'t>> {
    match node.kind() {
        "property_identifier"
        | "private_property_identifier"
        | "identifier"
        | "shorthand_property_identifier"
        | "shorthand_property_identifier_pattern" => Some(Literal {
            text: source.text(node),
            start: node.start_byte(),
        }),
        "string" => literal(node, source).filter(|own| !own.text.is_empty()),
        "computed_property_name" => member_name(
            first_child(node).filter(|own| own.kind() == "string")?,
            source,
        ),
        _ => None,
    }
}

/// Whether a node is a function with variables of its own.
pub(super) fn is_function(kind: &str) -> bool {
    is_declared_function(kind)
        || is_function_value(kind)
        || matches!(
            kind,
            "method_definition" | "method_signature" | "abstract_method_signature"
        )
}

/// Whether a function is there before its line is reached.
pub(super) fn is_declared_function(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration" | "generator_function_declaration" | "function_signature"
    )
}

fn is_function_value(kind: &str) -> bool {
    matches!(
        kind,
        "function_expression" | "generator_function" | "arrow_function"
    )
}

pub(super) fn is_class(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration" | "abstract_class_declaration" | "class"
    )
}

/// The value without the brackets around it and without what only the compiler reads.
pub(super) fn inner<'t>(node: Node<'t>, source: &Source<'t>) -> Node<'t> {
    let mut node = node;
    loop {
        let is_wrapping = match node.kind() {
            "parenthesized_expression" | "satisfies_expression" => true,
            "as_expression" => is_const_assertion(node, source),
            _ => false,
        };
        let Some(own) = is_wrapping.then(|| first_child(node)).flatten() else {
            return node;
        };
        node = own;
    }
}

/// `x as const`.
pub(super) fn is_const_assertion(node: Node<'_>, source: &Source<'_>) -> bool {
    let last = node.child(node.child_count().saturating_sub(1));
    last.is_some_and(|last| source.text(last) == "const")
}

/// The type that `satisfies` holds a value to.
pub(super) fn satisfied<'t>(node: Node<'t>) -> Option<Node<'t>> {
    let mut node = node;
    while matches!(
        node.kind(),
        "parenthesized_expression" | "satisfies_expression"
    ) {
        if node.kind() == "satisfies_expression" {
            return named_children(node).get(1).copied();
        }
        node = first_child(node)?;
    }
    None
}

pub(super) fn holds(node: Node<'_>) -> Option<Holds> {
    match node.kind() {
        kind if is_function_value(kind) => Some(Holds::Function),
        "class" => Some(Holds::Class),
        "object" => Some(Holds::Object),
        _ => None,
    }
}

/// The text of the module that `require('x')` or `await import('x')` takes in, by the node of it.
pub(super) fn module_taken<'t>(node: Node<'t>, source: &Source<'t>) -> Option<Node<'t>> {
    let node = match node.kind() {
        "await_expression" => {
            let call = first_child(node)?;
            let function = call.child_by_field_name("function")?;
            (function.kind() == "import").then_some(call)?
        }
        "call_expression" => {
            let function = node.child_by_field_name("function")?;
            (source.text(function) == "require").then_some(node)?
        }
        _ => return None,
    };
    let argument = first_child(node.child_by_field_name("arguments")?)?;
    literal(argument, source).map(|_| argument)
}

/// The names that a pattern gives values to, each by its node.
pub(super) fn names_in(pattern: Node<'_>) -> Vec<Node<'_>> {
    let mut found = Vec::new();
    let mut waiting = vec![pattern];
    while let Some(node) = waiting.pop() {
        match node.kind() {
            "identifier" | "shorthand_property_identifier_pattern" => found.push(node),
            "pair_pattern" => waiting.extend(node.child_by_field_name("value")),
            "assignment_pattern" | "object_assignment_pattern" => {
                waiting.extend(node.child_by_field_name("left"));
            }
            "object_pattern" | "array_pattern" | "rest_pattern" | "parenthesized_expression" => {
                waiting.extend(named_children(node).into_iter().rev());
            }
            _ => {}
        }
    }
    found
}

/// The pattern of a parameter, without the value that it has when none is given.
pub(super) fn parameter(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "required_parameter" | "optional_parameter" => node.child_by_field_name("pattern"),
        "comment" | "decorator" => None,
        _ => Some(node),
    }
}

/// The name that a module gives to what it consists of.
pub(super) const DEFAULT: &str = "default";

/// The token of a node itself that is written so. Words like these stand before what is declared, and
/// there are few of them.
pub(super) fn token<'t>(node: Node<'t>, written: &str) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    let own = node.children(&mut cursor);
    let mut first = own.filter(|child| !is_comment(*child)).take(16);
    first.find(|child| child.kind() == written)
}

/// Whether a member or a call has a `?.` of its own, for which each grammar has another node.
pub(super) fn is_optional(node: Node<'_>) -> bool {
    node.child_by_field_name("optional_chain").is_some() || has_token(node, "?.")
}

pub(super) fn has_token(node: Node<'_>, written: &str) -> bool {
    token(node, written).is_some()
}
