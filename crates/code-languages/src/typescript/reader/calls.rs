//! Calls, and members that are taken without calling them.

use tree_sitter::Node;
use yw_code_model::facts::{ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::values::{Tag, Value, taken};
use super::{Left, Reader, terms};
use crate::typescript::written::{
    Fixed, first_child, is_no_expression, is_optional, named_children, own_child,
};

/// How a member is taken.
#[derive(Debug, Clone, Copy)]
pub(super) struct Way<'t> {
    pub(super) name: &'t str,
    /// Where the name stands, and all of the expression.
    pub(super) place: Span,
    pub(super) at: Span,
    /// Whether nothing is done when the object is missing.
    pub(super) is_optional: bool,
    pub(super) role: ReferenceRole,
}

impl<'t> Reader<'t, '_> {
    /// Notes that a name is there to be called, through whatever stands around it.
    pub(super) fn mark_called(&mut self, call: Node<'t>) {
        let mut own = call
            .child_by_field_name("function")
            .or_else(|| call.child_by_field_name("constructor"));
        while let Some(node) = own {
            own = match node.kind() {
                "parenthesized_expression"
                | "non_null_expression"
                | "satisfies_expression"
                | "as_expression"
                | "instantiation_expression" => first_child(node),
                "sequence_expression" | "type_assertion" => named_children(node).last().copied(),
                _ => {
                    self.roles.insert(node.id(), ReferenceRole::Call);
                    None
                }
            };
        }
    }

    /// Notes that a name behind `instanceof` is there for the type of its objects.
    pub(super) fn mark_class_of_check(&mut self, node: Node<'t>) {
        if self.operator(node) == "instanceof"
            && let Some(class) = node.child_by_field_name("right")
        {
            self.roles.insert(class.id(), ReferenceRole::Type);
        }
    }

    fn role_of(&mut self, node: Node<'t>) -> ReferenceRole {
        self.roles
            .remove(&node.id())
            .unwrap_or(ReferenceRole::Value)
    }

    pub(super) fn member(&mut self, left: &mut Left<'t>) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let role = self.role_of(node);
        let of = self.taken_value(left, "object");
        let name = own_child(node, "property");
        let Some((name, place)) = name.and_then(|name| self.member_name(name)) else {
            return Value::unknown(at);
        };
        let way = Way {
            name,
            place,
            at,
            is_optional: is_optional(node),
            role,
        };
        self.member_of(of, way)
    }

    /// `x['name']` and `x[0]`. What another index gives, only a run tells.
    pub(super) fn subscript(&mut self, left: &mut Left<'t>) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let role = self.role_of(node);
        let of = self.taken_value(left, "object");
        let index = self.taken_value(left, "index");
        let is_optional = is_optional(node);
        if let Some(Fixed::Text(_)) = index.fixed
            && let Some((name, place)) = node
                .child_by_field_name("index")
                .and_then(|own| self.member_name(own))
        {
            let way = Way {
                name,
                place,
                at,
                is_optional,
                role,
            };
            return self.member_of(of, way);
        }
        let term = if let Some(Fixed::Number(digits)) = index.fixed {
            digits.parse().map_or_else(
                |_| terms::at_some_index(&of.term, at),
                |index| terms::at_index(&of.term, index, at),
            )
        } else {
            terms::at_some_index(&of.term, at)
        };
        Value {
            asked: Some(index.at),
            ..Value::of(term, at)
        }
    }

    pub(super) fn member_of(&mut self, of: Value<'t>, way: Way<'t>) -> Value<'t> {
        let Way { name, at, .. } = way;
        let within = of.within.as_ref();
        if let Some(within) = within.filter(|within| self.is_within(within, false, name)) {
            return self.read_from(within, name, (at, way.place), way.role, None);
        }
        // Behind a `?.` that gave nothing the rest of the chain does not run.
        let is_chained = way.is_optional || of.bare.is_some();
        let whole = of.bare.unwrap_or(of.term);
        let receiver = if way.is_optional {
            terms::there(whole, at)
        } else {
            whole
        };
        let target = Target::Member {
            receiver: receiver.clone(),
            name: name.to_owned(),
        };
        self.refer(way.role, name, target, way.place);
        let result = terms::result_of_member(receiver.clone(), name, at);
        let value = Value {
            tag: of.place.map(|of| Tag {
                of,
                member: name,
                at,
            }),
            called: Some(result),
            takes_types: true,
            ..Value::of(terms::member(receiver, name, at), at)
        };
        if is_chained { chained(value) } else { value }
    }

    pub(super) fn call(&mut self, left: &mut Left<'t>) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        match node.child_by_field_name("function").map(|own| own.kind()) {
            // A type names what the module has, and waits for nothing.
            Some("import") if is_no_expression(node) => return self.require(node),
            Some("import") => return self.import_later(node),
            Some("super") => {
                let own = self.classes.last().and_then(|class| class.parent.clone());
                if let (Some(path), Some(word)) = (own, node.child_by_field_name("function")) {
                    let at = self.source.span(word);
                    self.refer(ReferenceRole::Call, "super", Target::Path(path), at);
                }
                return Value::unknown(at);
            }
            _ => {}
        }
        let of = self.taken_value(left, "function");
        let of = of.given(self.type_arguments(node));
        match of.foreign {
            Some("require") => return self.require(node),
            Some("eval") => {
                self.gap(GapReason::DynamicRegistration, at);
                self.lose_all();
            }
            Some("Function") => self.gap(GapReason::DynamicRegistration, at),
            _ => {}
        }
        let is_chained = of.bare.is_some() || is_optional(node);
        let term = self.result_of_call(of, at);
        let value = Value::of(term, at);
        if is_chained { chained(value) } else { value }
    }

    /// What calling a value gives. When the text does not tell what runs, that is a gap.
    fn result_of_call(&mut self, of: Value<'t>, at: Span) -> Term {
        if let Some(result) = of.called {
            return result;
        }
        self.gap(GapReason::DynamicName, of.asked.unwrap_or(of.at));
        terms::called(&of.term, at)
    }

    /// `new X`, or `new` with a class that the program finds.
    pub(super) fn creation(&mut self, left: &mut Left<'t>) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let of = taken(left, "constructor").unwrap_or_else(|| Value::unknown(at));
        let given = self.type_arguments(node);
        if let Some(name) = of.foreign {
            if name == "Function" {
                self.gap(GapReason::DynamicRegistration, at);
            }
            return Value::of(terms::nameless(name, given, at), at);
        }
        if of.called.is_none() {
            self.gap(GapReason::DynamicName, of.asked.unwrap_or(of.at));
        }
        let term = terms::instance(&of.term, given, at);
        Value::of(term.unwrap_or_else(|| terms::unknown(at)), at)
    }

    /// What a decorator stands on may be replaced by whatever it gives.
    pub(super) fn meet_decorator(&mut self, node: Node<'t>, around: Option<Node<'t>>) {
        let is_of_parameter = around.is_some_and(|around| {
            matches!(around.kind(), "required_parameter" | "optional_parameter")
        });
        if !is_of_parameter {
            self.gap(GapReason::DynamicRegistration, self.source.span(node));
        }
    }
}

/// A value that is missing when what stands before a `?.` is.
fn chained(value: Value<'_>) -> Value<'_> {
    let at = value.at;
    let term = terms::or_null(value.term.clone(), terms::null(at), at);
    Value {
        bare: Some(value.term),
        term,
        ..value
    }
}
