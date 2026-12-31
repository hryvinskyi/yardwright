//! What code puts into `exports` and `module.exports`, by an assignment or by a call.

use tree_sitter::Node;

use super::written::{
    DEFAULT, first_child, has_token, inner, literal, member_name, module_taken, named_children,
};
use crate::parts::source::Source;

/// The name that says how a file was compiled. It is nothing that code would ask for.
pub(super) const MARK: &str = "__esModule";

/// By which of its two names the object is changed that a file passes on. They part when one of
/// them is given another object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Through {
    Exports,
    Module,
}

/// What an assignment puts there.
#[derive(Debug, Clone, Copy)]
pub(super) enum Passed<'t> {
    /// Everything at once.
    All,
    /// One name.
    One(Node<'t>),
    /// A name that is only known when the code runs, by what makes it.
    Any(Node<'t>),
}

/// What a call puts there.
#[derive(Debug, Clone, Copy)]
pub(super) enum Gift<'t> {
    /// A name with its value, if the text tells that.
    One(Node<'t>, Option<Node<'t>>),
    /// The members of an object that is written out.
    Members(Node<'t>),
    /// Everything of another module, by the text that names it.
    Module(Node<'t>),
    /// Names that are only known when the code runs, by what makes them.
    Any(Node<'t>),
}

/// Which name of the object it is that a node writes.
pub(super) fn through(node: Node<'_>, source: &Source<'_>) -> Option<Through> {
    match source.text(node) {
        "exports" => Some(Through::Exports),
        "module.exports" => Some(Through::Module),
        _ => None,
    }
}

/// Reads the left side of an assignment as one that passes something to other files.
pub(super) fn passed<'t>(left: Node<'t>, source: &Source<'t>) -> Option<(Through, Passed<'t>)> {
    let field = match left.kind() {
        "member_expression" => "property",
        "subscript_expression" => "index",
        _ => return None,
    };
    if through(left, source) == Some(Through::Module) {
        return Some((Through::Module, Passed::All));
    }
    let through = through(left.child_by_field_name("object")?, source)?;
    let name = left.child_by_field_name(field)?;
    let is_index = left.kind() == "subscript_expression";
    let own = if !is_index || (name.kind() == "string" && literal(name, source).is_some()) {
        Passed::One(name)
    } else {
        Passed::Any(name)
    };
    Some((through, own))
}

/// The object that a value is, when it is the one that the file passes on. `Object.assign` gives
/// back what it put something into.
pub(super) fn same_object(value: Node<'_>, source: &Source<'_>) -> Option<Through> {
    through(value, source).or_else(|| {
        let own = called(value, source).filter(|(name, _)| *name == "Object.assign");
        through(*own?.1.first()?, source)
    })
}

/// Whether a name that is given this value stands for something that it did not before: it is not
/// told that there is nothing yet, and not given itself.
pub(super) fn says_new<'t>(name: &str, value: Node<'t>, source: &Source<'t>) -> bool {
    let is_itself = match passed(value, source) {
        Some((_, Passed::One(own))) => member_name(own, source).is_some_and(|own| own.text == name),
        Some((_, Passed::All | Passed::Any(_))) | None => false,
    };
    let is_module = name == DEFAULT && same_object(value, source).is_some();
    !is_itself && !is_module && !says_nothing(value, source)
}

pub(super) fn says_nothing<'t>(value: Node<'t>, source: &Source<'t>) -> bool {
    match value.kind() {
        "null" | "undefined" => true,
        "identifier" => source.text(value) == "undefined",
        "unary_expression" => has_token(value, "void"),
        _ => false,
    }
}

/// What a call puts into the object that the file passes on.
pub(super) fn gifts<'t>(call: Node<'t>, source: &Source<'t>) -> Option<(Through, Vec<Gift<'t>>)> {
    let (object, gifts) = gifts_to_any(call, source)?;
    Some((through(object, source)?, gifts))
}

/// What a call puts into an object, and into which.
pub(super) fn gifts_to_any<'t>(
    call: Node<'t>,
    source: &Source<'t>,
) -> Option<(Node<'t>, Vec<Gift<'t>>)> {
    let (name, arguments) = called(call, source)?;
    let (own, rest) = arguments.split_first()?;
    let gifts = match (name, rest) {
        ("Object.assign", all) => {
            let given = all.iter().filter(|one| !says_nothing(**one, source));
            given.map(|one| assigned(*one, source)).collect()
        }
        ("Object.defineProperty" | "Reflect.defineProperty", [name, own, ..]) => {
            vec![defined(*name, inner(*own, source), source)]
        }
        ("Object.defineProperties", [all, ..]) => {
            let all = inner(*all, source);
            if all.kind() == "object" {
                let members = named_children(all).into_iter();
                members.map(|one| described(one, source)).collect()
            } else {
                vec![Gift::Any(all)]
            }
        }
        _ => return None,
    };
    Some((*own, gifts))
}

/// The function that a call names and what it is given. Only names of the language are looked for.
fn called<'t>(call: Node<'t>, source: &Source<'t>) -> Option<(&'t str, Vec<Node<'t>>)> {
    if call.kind() != "call_expression" {
        return None;
    }
    let name = source.text(call.child_by_field_name("function")?);
    let is_known = name.starts_with("Object.") || name.starts_with("Reflect.");
    let arguments = call.child_by_field_name("arguments").filter(|_| is_known)?;
    Some((name, named_children(arguments)))
}

fn assigned<'t>(value: Node<'t>, source: &Source<'t>) -> Gift<'t> {
    let value = inner(value, source);
    if value.kind() == "object" {
        return Gift::Members(value);
    }
    module_taken(value, source).map_or(Gift::Any(value), Gift::Module)
}

/// `'name', { value: x }`.
fn defined<'t>(name: Node<'t>, own: Node<'t>, source: &Source<'t>) -> Gift<'t> {
    if name.kind() == "string" && literal(name, source).is_some() {
        Gift::One(name, value_of(own, source))
    } else {
        Gift::Any(name)
    }
}

/// `name: { value: x }`.
fn described<'t>(member: Node<'t>, source: &Source<'t>) -> Gift<'t> {
    let key = member.child_by_field_name("key");
    let own = member.child_by_field_name("value");
    match key.filter(|key| member_name(*key, source).is_some()) {
        Some(key) => Gift::One(
            key,
            own.and_then(|own| value_of(inner(own, source), source)),
        ),
        None => Gift::Any(key.unwrap_or(member)),
    }
}

/// The value of a property by its description: what stands there, or what its getter returns.
fn value_of<'t>(own: Node<'t>, source: &Source<'t>) -> Option<Node<'t>> {
    if own.kind() != "object" {
        return None;
    }
    named_children(own).into_iter().find_map(|member| {
        let key = match member.kind() {
            "pair" => member.child_by_field_name("key")?,
            "method_definition" => member.child_by_field_name("name")?,
            _ => return None,
        };
        let value = member.child_by_field_name("value");
        match member_name(key, source)?.text {
            "value" => value.map(|value| inner(value, source)),
            "get" => returned(value.unwrap_or(member), source),
            _ => None,
        }
    })
}

/// What a function returns that does nothing else.
fn returned<'t>(function: Node<'t>, source: &Source<'t>) -> Option<Node<'t>> {
    let body = function.child_by_field_name("body")?;
    if body.kind() != "statement_block" {
        return Some(inner(body, source));
    }
    match named_children(body).as_slice() {
        [only] if only.kind() == "return_statement" => {
            first_child(*only).map(|value| inner(value, source))
        }
        _ => None,
    }
}
