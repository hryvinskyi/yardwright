//! Functions, their parameters, and what they give.

use std::collections::HashMap;

use tree_sitter::Node;
use yw_code_model::facts::{DeclarationKind, LocalId, Parameter};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{MOST_TERM_NODES, Origin, Term, TermKind};

use super::flow::Opened;
use super::items::New;
use super::values::Value;
use super::{Gives, Reader, taken, terms};
use crate::parts::limits::is_name;
use crate::parts::scopes::Reach;
use crate::parts::walk::Open;
use crate::php::comments::Comment;
use crate::php::outline::{Body, Change};
use crate::php::written::{parameter, variable};

/// The methods that stand in for members which their class does not declare.
const STANDING_IN: [&str; 4] = ["__call", "__callstatic", "__get", "__set"];

/// A function that the walk is in, or the file itself.
#[derive(Debug, Default)]
pub(super) struct Frame<'t, 'r> {
    pub(super) body: Option<&'r Body<'t>>,
    /// The declaration of a function that has a name.
    id: Option<LocalId>,
    /// Whether its body stands in the text.
    has_body: bool,
    /// Whether `$this` is an object in it.
    pub(super) has_object: bool,
    pub(super) is_generator: bool,
    returned: Vec<Term>,
    /// What the comment before it says of its parameters and of what it gives.
    parameters: HashMap<&'t str, Term>,
    result: Option<Term>,
    /// The parameter that comes next is a property with this said of it.
    property: Option<Term>,
    /// How many loops the present place is in.
    pub(super) loops: usize,
    /// How often anything at all may have been done to its variables.
    pub(super) losses: usize,
}

impl<'t, 'r> Frame<'t, 'r> {
    pub(super) fn of_file(body: Option<&'r Body<'t>>) -> Self {
        Self {
            body,
            has_body: true,
            ..Self::default()
        }
    }

    pub(super) fn returns(&mut self, term: Term) {
        // One more than a type can hold says that they are too many.
        if self.returned.len() <= MOST_TERM_NODES && !self.returned.contains(&term) {
            self.returned.push(term);
        }
    }

    /// What it gives by its text, when nobody states it.
    fn found(&mut self, at: Span) -> Term {
        if self.is_generator || !self.has_body {
            return terms::unknown(at);
        }
        let returned = std::mem::take(&mut self.returned);
        let all = terms::union(returned, at);
        terms::inferred(all.unwrap_or_else(|| terms::null(at)))
    }
}

impl<'t> Reader<'t, '_> {
    pub(super) fn enter_function(&mut self, node: Node<'t>, comment: &Comment<'t>) {
        let (names, bounds) = self.templates(comment);
        let id = node.child_by_field_name("name").and_then(|name| {
            self.declare(New {
                generics: names,
                ..New::of(
                    node,
                    self.source.text(name),
                    self.source.span(name),
                    DeclarationKind::Function,
                )
            })
        });
        self.generics.push(bounds);
        self.later(node, Opened::Generics);
        self.enter_body(node, id, false, comment);
    }

    pub(super) fn enter_method(&mut self, node: Node<'t>, comment: &Comment<'t>) {
        let (names, bounds) = self.templates(comment);
        let written = self.modifiers(node);
        let id = node.child_by_field_name("name").and_then(|own| {
            let name = self.source.text(own);
            let lower = name.to_ascii_lowercase();
            if self.declares && STANDING_IN.contains(&lower.as_str()) {
                self.gap(GapReason::DynamicRegistration, self.source.span(own), None);
            }
            let is_closed = lower == "__construct" || self.is_closed(&written);
            self.declare_member(New {
                generics: names,
                visibility: written.visibility,
                replaceable: !is_closed,
                ..New::of(node, name, self.source.span(own), DeclarationKind::Method)
            })
        });
        self.generics.push(bounds);
        self.later(node, Opened::Generics);
        self.enter_body(node, id, !written.is_static, comment);
    }

    fn enter_body(
        &mut self,
        node: Node<'t>,
        id: Option<LocalId>,
        has_object: bool,
        comment: &Comment<'t>,
    ) {
        if let Some(id) = id {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
        let parameters = self.hear(|meaning, source| comment.parameters(source, meaning));
        let result = self.hear(|meaning, source| comment.result(source, meaning));
        // Of two that speak of one name the later one counts.
        let parameters = parameters.into_iter();
        let parameters = parameters.filter_map(|said| Some((said.name?, said.term)));
        self.functions.push(Frame {
            body: self.outline.body(node),
            id,
            has_body: node.child_by_field_name("body").is_some(),
            has_object,
            parameters: parameters.collect(),
            result,
            ..Frame::default()
        });
        self.scopes.open(Reach::Function);
        self.later(node, Opened::Function);
    }

    /// Whether `$this` is an object in a function that is written as a value here.
    fn has_object_in(&self, node: Node<'t>) -> bool {
        let is_static = node.child_by_field_name("static_modifier").is_some();
        !is_static && self.functions.last().is_some_and(|own| own.has_object)
    }

    /// A function as a value has those variables of the ones around it that it names, as they are
    /// where it is made.
    pub(super) fn enter_closure(&mut self, node: Node<'t>) {
        let has_object = self.has_object_in(node);
        let mut taken = Vec::new();
        let mut cursor = node.walk();
        let clause = node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "anonymous_function_use_clause");
        if let Some(clause) = clause {
            let mut cursor = clause.walk();
            taken.extend(clause.named_children(&mut cursor).filter_map(|own| {
                let own = if own.kind() == "by_ref" {
                    own.named_child(0)?
                } else {
                    own
                };
                let name = variable(own, self.source)?;
                let at = self.source.span(own);
                Some((name, self.type_of_variable(name, at), at))
            }));
        }
        let object = self.scopes.get("this").cloned();
        self.functions.push(Frame {
            has_object,
            ..Frame::of_file(self.outline.body(node))
        });
        self.scopes.open(Reach::Function);
        self.later(node, Opened::Function);
        for (name, term, at) in taken {
            self.tell(name, at, &term);
            self.scopes.bind(name, Some(term));
        }
        if let Some(object) = object {
            self.scopes.bind("this", Some(object));
        }
    }

    /// An arrow function sees every variable around it and changes none of them.
    pub(super) fn enter_arrow(&mut self, node: Node<'t>) {
        let has_object = self.has_object_in(node);
        let losses = self.functions.last().map_or(0, |own| own.losses);
        let body = self.outline.body(node);
        self.functions.push(Frame {
            has_object,
            losses,
            ..Frame::of_file(body)
        });
        self.scopes.open(Reach::Closure);
        self.later(node, Opened::Function);
        let changed = body.map(|own| own.changed_in(node.byte_range()));
        for change in changed.unwrap_or_default() {
            if let Change::One(name) = change {
                let outside = self.scopes.get(name).cloned();
                self.scopes.bind(name, outside);
            }
        }
    }

    /// The code of a property that runs when it is read or written.
    pub(super) fn enter_hook(&mut self, node: Node<'t>) {
        let value = self.members.term.clone();
        self.functions.push(Frame {
            has_object: true,
            ..Frame::of_file(self.outline.body(node))
        });
        self.scopes.open(Reach::Function);
        self.later(node, Opened::Function);
        // The language gives this name to what is written, unless the hook states another one.
        if node.child_by_field_name("parameters").is_none() {
            self.scopes.bind("value", value);
        }
    }

    pub(super) fn enter_parameter(&mut self, comment: &Comment<'t>) {
        let said = self.hear(|meaning, source| comment.variables(source, meaning));
        if let Some(own) = self.functions.last_mut() {
            own.property = said.into_iter().next().map(|said| said.term);
        }
    }

    pub(super) fn leave_parameter(&mut self, left: &mut Open<'t, Gives<'t>>) {
        let node = left.node;
        let Some((own, is_shared)) = parameter(node) else {
            return;
        };
        let (Some(name), Some(inner)) = (variable(own, self.source), own.named_child(0)) else {
            return;
        };
        let at = self.source.span(own);
        let native = taken(left, "type").and_then(Gives::into_type);
        let default = taken(left, "default_value").and_then(Gives::into_value);
        let native = native.map(|native| match default {
            // A class with `null` for its default takes `null` too.
            Some(value) if value.term.kind == TermKind::Null => {
                terms::union([native.clone(), value.term], at).unwrap_or(native)
            }
            _ => native,
        });
        let frame = self.functions.last_mut();
        let said = frame.and_then(|frame| {
            let of_property = frame.property.take();
            of_property.or_else(|| frame.parameters.get(name).cloned())
        });
        let term = terms::settled(native, said, at).unwrap_or_else(|| terms::unknown(at));
        if node.kind() == "property_promotion_parameter" {
            let written = self.modifiers(node);
            self.declare_member(New {
                visibility: written.visibility,
                replaceable: !self.is_closed(&written),
                result: Some(term.clone()),
                ..New::of(node, name, self.source.span(inner), DeclarationKind::Field)
            });
        }
        let term = if node.kind() == "variadic_parameter" {
            terms::array_of(term, at)
        } else {
            term
        };
        let id = self.functions.last().and_then(|own| own.id);
        if let Some(own) = id.and_then(|id| self.facts.declaration(id))
            && is_name(name)
        {
            own.parameters.push(Parameter {
                name: name.to_owned(),
                term: term.clone(),
            });
        }
        let term = if is_shared || self.is_out_of_sight(name) {
            terms::unknown(at)
        } else {
            term
        };
        self.tell(name, at, &term);
        self.set(name, term);
    }

    pub(super) fn leave_function(&mut self, left: &mut Open<'t, Gives<'t>>) {
        let native = taken(left, "return_type").and_then(Gives::into_type);
        let at = self.source.span(left.node);
        let Some(own) = self.functions.last_mut() else {
            return;
        };
        let said = own.result.take();
        let id = own.id;
        let result = terms::settled(native, said, at).unwrap_or_else(|| own.found(at));
        if let Some(own) = id.and_then(|id| self.facts.declaration(id)) {
            own.result = result;
        }
    }

    pub(super) fn leave_closure(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let native = taken(left, "return_type").and_then(Gives::into_type);
        let given = taken(left, "body").and_then(Gives::into_value);
        let result = native.unwrap_or_else(|| {
            let Some(own) = self.functions.last_mut() else {
                return terms::unknown(at);
            };
            if let Some(given) = given {
                own.returns(given.term);
            } else if left.node.kind() == "arrow_function" {
                own.returns(terms::unknown(at));
            }
            own.found(at)
        });
        Value {
            is_callable: true,
            ..Value::of(terms::function(result, at, Origin::Declared), at)
        }
    }
}
