//! Variables: what each is given, and what it is where it is read.

use tree_sitter::Node;
use yw_code_model::facts::Local;
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::flow::{MOST_LOSSES, Opened};
use super::values::Value;
use super::{Gives, Reader, terms};
use crate::parts::limits::is_name;
use crate::parts::walk::Open;
use crate::php::comments::Comment;
use crate::php::written::{root, variable};

impl<'t> Reader<'t, '_> {
    /// Whether a variable stands where it is given a value and not where it is read.
    pub(super) fn is_target(
        &self,
        left: &Open<'t, Gives<'t>>,
        above: &Open<'t, Gives<'t>>,
    ) -> bool {
        match above.node.kind() {
            "list_literal"
            | "pair"
            | "catch_clause"
            | "global_declaration"
            | "unset_statement"
            | "anonymous_function_use_clause"
            | "simple_parameter"
            | "variadic_parameter"
            | "property_promotion_parameter"
            | "by_ref" => true,
            "assignment_expression" | "reference_assignment_expression" => {
                left.field == Some("left")
            }
            "static_variable_declaration" | "property_element" => left.field == Some("name"),
            "foreach_statement" => self
                .targets
                .last()
                .is_some_and(|(_, target)| *target == left.node),
            _ => false,
        }
    }

    pub(super) fn read_variable(&mut self, name: &'t str, at: Span) -> Value<'t> {
        let term = self.type_of_variable(name, at);
        self.tell(name, at, &term);
        Value {
            place: Some(name),
            root: Some(name),
            ..Value::of(term, at)
        }
    }

    pub(super) fn type_of_variable(&self, name: &str, at: Span) -> Term {
        let function = self.functions.last();
        if function.is_none_or(|own| own.losses > MOST_LOSSES) {
            return terms::unknown(at);
        }
        if let Some(term) = self.scopes.get(name) {
            return term.clone();
        }
        if name == "this" && function.is_some_and(|own| own.has_object) {
            return terms::stated(TermKind::This, at);
        }
        terms::unknown(at)
    }

    /// States the type of a variable at a place.
    pub(super) fn tell(&mut self, name: &str, at: Span, term: &Term) {
        if let Some(site) = self.source.site(at).filter(|_| is_name(name)) {
            self.facts.local(Local {
                name: name.to_owned(),
                site,
                term: term.clone(),
            });
        }
    }

    /// Gives a variable another value.
    pub(super) fn assign(&mut self, name: &'t str, term: Term, at: Span) -> Term {
        let said = self.said.iter().position(|(own, _)| *own == name);
        let term = match said.map(|own| self.said.remove(own)) {
            Some((_, said)) => terms::given_as(term, said, at),
            None if self.is_out_of_sight(name) => terms::unknown(at),
            None => term,
        };
        self.set(name, term.clone());
        self.given
            .insert(name, usize::try_from(at.start).unwrap_or(usize::MAX));
        term
    }

    pub(super) fn set(&mut self, name: &str, term: Term) {
        if self.scopes.knows(name) {
            self.scopes.assign(name, term);
        } else {
            self.scopes.bind(name, Some(term));
        }
    }

    /// Gives a value to whatever stands for it, and takes it apart where a list does.
    pub(super) fn assign_to(&mut self, target: Node<'t>, term: Term) {
        let mut waiting = vec![(target, term)];
        while let Some((node, term)) = waiting.pop() {
            match node.kind() {
                "variable_name" => {
                    let at = self.source.span(node);
                    if let Some(name) = variable(node, self.source) {
                        let term = self.assign(name, term, at);
                        self.tell(name, at, &term);
                    }
                }
                "by_ref" => waiting.extend(node.named_child(0).map(|own| (own, term))),
                "dynamic_variable_name" => self.lose_all(),
                "subscript_expression" => {
                    let own = root(node);
                    if let Some(name) = variable(own, self.source) {
                        let at = self.source.span(own);
                        let is_filled = node.named_child(0) == Some(own);
                        let known = (is_filled && self.scopes.knows(name))
                            .then(|| self.type_of_variable(name, at));
                        let term = if is_filled {
                            terms::filled(known, term, at)
                        } else {
                            terms::unknown(at)
                        };
                        self.assign(name, term, at);
                    } else {
                        self.put(node, term);
                    }
                }
                "member_access_expression" | "scoped_property_access_expression" => {
                    self.put(node, term);
                }
                "list_literal" => {
                    let at = self.source.span(node);
                    let element = terms::element(&term, at);
                    let mut parts = Vec::new();
                    let mut cursor = node.walk();
                    for part in node.children(&mut cursor) {
                        if part.kind() == "=>" {
                            // What stood before it was a key, which is only read.
                            parts.pop();
                        } else if part.is_named() && !part.is_extra() {
                            parts.push((part, element.clone()));
                        }
                    }
                    waiting.extend(parts.into_iter().rev());
                }
                _ => {}
            }
        }
    }

    /// An assignment, which is a value too.
    pub(super) fn assigned(&mut self, target: Node<'t>, value: Value<'t>) -> Value<'t> {
        self.assign_to(target, value.term.clone());
        let place = variable(target, self.source);
        let term = match place {
            Some(name) => self.type_of_variable(name, value.at),
            None => value.term,
        };
        Value {
            place,
            root: place,
            checks: value.checks,
            ..Value::of(term, value.at)
        }
    }

    /// What a comment before a node says of variables. Of a statement that gives them a value it
    /// speaks of that value.
    pub(super) fn hear_variables(&mut self, comment: &Comment<'t>, statement: Option<Node<'t>>) {
        let said = self.hear(|meaning, source| comment.variables(source, meaning));
        if said.is_empty() {
            return;
        }
        let mut waiting = Vec::new();
        for own in said {
            let name = own.name.or_else(|| {
                let given = statement?.named_child(0)?;
                let target = given.child_by_field_name("left")?;
                variable(target, self.source)
            });
            let Some(name) = name else { continue };
            self.set(name, own.term.clone());
            waiting.push((name, own.term));
        }
        if let Some(statement) = statement {
            self.said = waiting;
            self.later(statement, Opened::Said);
        }
    }
}
