//! What conditions say of the variables in them.

use tree_sitter::Node;
use yw_code_model::terms::{Term, TermKind};

use super::super::terms;
use super::super::written::{only, parts};
use super::Reader;
use super::annotations::Depth;
use super::names::Meaning;
use crate::parts::checks::{Check, Checks};

/// How many conditions that lie inside each other are taken apart.
const DEEPEST_CONDITION: usize = 16;

impl<'t> Reader<'t, '_> {
    /// What a condition says by being true and by being false.
    pub(super) fn checks(&mut self, node: Node<'t>) -> Checks<'t> {
        self.checks_within(node, 0)
    }

    fn checks_within(&mut self, node: Node<'t>, depth: usize) -> Checks<'t> {
        if depth >= DEEPEST_CONDITION {
            return Checks::default();
        }
        let at = self.source.span(node);
        match node.kind() {
            "identifier" | "attribute" => Checks::is_set(self.place(node), at),
            "named_expression" => {
                let name = node.child_by_field_name("name");
                Checks::is_set(name.and_then(|name| self.place(name)), at)
            }
            "parenthesized_expression" => only(node).map_or_else(Checks::default, |inner| {
                self.checks_within(inner, depth + 1)
            }),
            "not_operator" => node
                .child_by_field_name("argument")
                .map_or_else(Checks::default, |argument| {
                    self.checks_within(argument, depth + 1).turned()
                }),
            "boolean_operator" => {
                let (Some(left), Some(right)) = (
                    node.child_by_field_name("left"),
                    node.child_by_field_name("right"),
                ) else {
                    return Checks::default();
                };
                let left = self.checks_within(left, depth + 1);
                let right = self.checks_within(right, depth + 1);
                let is_or = node
                    .child_by_field_name("operator")
                    .is_some_and(|operator| operator.kind() == "or");
                if is_or {
                    left.turned().and(right.turned()).turned()
                } else {
                    left.and(right)
                }
            }
            "comparison_operator" => self.compared(node),
            "call" => self.instance_check(node),
            _ => Checks::default(),
        }
    }

    /// The place of a value that a check can say something of: a variable, or an attribute of the
    /// own object.
    fn place(&mut self, node: Node<'t>) -> Option<&'t str> {
        match node.kind() {
            "identifier" => Some(self.source.text(node)),
            "attribute" => {
                let object = node.child_by_field_name("object")?;
                let attribute = node.child_by_field_name("attribute")?;
                if !self.is_receiver(object) {
                    return None;
                }
                let place = self.source.text(node);
                // The attribute is held as a variable is, from the first check of it on.
                if !self.scopes.knows(place) {
                    let at = self.source.span(node);
                    let this = terms::stated(TermKind::This, self.source.span(object));
                    let name = self.source.text(attribute);
                    self.scopes.bind(place, Some(terms::member(this, name, at)));
                }
                Some(place)
            }
            _ => None,
        }
    }

    /// `x is None`, `x != None` and their like.
    fn compared(&mut self, node: Node<'t>) -> Checks<'t> {
        let at = self.source.span(node);
        let sides = parts(node);
        let [one, other] = sides.as_slice() else {
            return Checks::default();
        };
        let mut cursor = node.walk();
        let operator: Vec<&str> = node
            .children(&mut cursor)
            .filter(|child| !child.is_named())
            .map(|child| child.kind())
            .collect();
        let subject = match (one.kind(), other.kind()) {
            (_, "none") => *one,
            ("none", _) => *other,
            _ => return Checks::default(),
        };
        let is_none = Checks::is(self.place(subject), terms::null(at), at);
        match operator.join(" ").as_str() {
            "is" | "==" => is_none,
            "is not" | "!=" => is_none.turned(),
            _ => Checks::default(),
        }
    }

    /// `isinstance(x, C)`.
    fn instance_check(&mut self, node: Node<'t>) -> Checks<'t> {
        let at = self.source.span(node);
        let (Some(function), Some(arguments)) = (
            node.child_by_field_name("function"),
            node.child_by_field_name("arguments"),
        ) else {
            return Checks::default();
        };
        let name = self.source.text(function);
        if name != "isinstance"
            || !matches!(self.meaning(name, function.start_byte()), Meaning::Builtin)
        {
            return Checks::default();
        }
        let arguments = parts(arguments);
        let [subject, class] = arguments.as_slice() else {
            return Checks::default();
        };
        let classes = if class.kind() == "tuple" {
            parts(*class)
        } else {
            vec![*class]
        };
        let classes: Vec<Term> = classes
            .into_iter()
            .map(|class| self.annotation(class, Depth::UNTOLD))
            .collect();
        if classes.iter().any(terms::is_unknown) {
            return Checks::default();
        }
        let Some(class) = terms::union(classes, at) else {
            return Checks::default();
        };
        Checks::is(self.place(*subject), class, at)
    }

    /// Takes over what checks say, for the rest of the way.
    pub(super) fn apply(&mut self, checks: &[Check<'t>]) {
        for check in checks {
            self.scopes
                .narrow(check.name, check.narrowing.clone(), Some(check.at));
        }
    }
}
