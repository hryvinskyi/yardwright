//! Functions, their parameters, and what they give.

use std::collections::HashMap;
use std::mem::take;

use tree_sitter::Node;
use yw_code_model::facts::{DeclarationKind, LocalId, Parameter};
use yw_code_model::place::Span;
use yw_code_model::terms::{MOST_TERM_NODES, Origin, Term};

use super::flow::Opened;
use super::items::New;
use super::members::Shape;
use super::values::{Value, taken};
use super::{Given, Left, Reader, terms};
use crate::parts::checks::Checks;
use crate::parts::limits::is_name;
use crate::parts::scopes::Reach;
use crate::typescript::comments::Comment;
use crate::typescript::written::{first_child, has_token, parameter};

/// What `this` is in a function.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Receiver {
    /// The object whose member runs.
    Object,
    /// The class itself.
    Class,
    /// Whoever calls it says so.
    #[default]
    Nobody,
}

/// What a function is of its declaration.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Part {
    #[default]
    Whole,
    /// One of the signatures that it is written with.
    Signature,
    Getter,
    Setter,
}

/// A function that the walk is in, or the file itself.
#[derive(Debug, Default)]
pub(super) struct Frame<'t> {
    pub(super) node: usize,
    /// The list of its parameters.
    list: Option<usize>,
    /// The declaration of a function that has a name.
    id: Option<LocalId>,
    part: Part,
    has_body: bool,
    pub(super) is_generator: bool,
    is_async: bool,
    returned: Vec<Term>,
    /// What the comment before it says of its parameters.
    said: HashMap<&'t str, Term>,
    /// What the text or a comment says that it gives.
    stated: Option<Term>,
    /// Whether its declaration has its result already.
    has_result: bool,
    /// How many loops the present place is in.
    pub(super) loops: usize,
    /// How often anything at all may have been done to its variables.
    pub(super) losses: usize,
}

impl<'t> Frame<'t> {
    pub(super) fn of_file(root: Node<'t>) -> Self {
        Self {
            node: root.id(),
            ..Self::default()
        }
    }

    /// The declaration that runs, unless it may have ended before the present place.
    pub(super) fn surely_running(&self) -> Option<LocalId> {
        self.id.filter(|_| self.returned.is_empty())
    }

    pub(super) fn returns(&mut self, term: Term) {
        // One more than a type can hold says that they are too many.
        if self.returned.len() <= MOST_TERM_NODES && !self.returned.contains(&term) {
            self.returned.push(term);
        }
    }
}

impl<'t> Reader<'t, '_> {
    pub(super) fn enter_function(&mut self, node: Node<'t>, comment: &Comment<'t>) {
        let id = node
            .child_by_field_name("name")
            .and_then(|name| self.declare_named(node, name, DeclarationKind::Function));
        if let Some(id) = id {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
        let given = Given {
            id,
            ..Given::default()
        };
        let part = if node.kind() == "function_signature" {
            Part::Signature
        } else {
            Part::Whole
        };
        self.enter_body(node, &given, part, comment);
    }

    pub(super) fn enter_function_value(&mut self, node: Node<'t>, comment: Comment<'t>) {
        let mut given = self.given.remove(&node.id()).unwrap_or_default();
        self.keep_own_name(node, given.id);
        if node.kind() == "arrow_function" {
            // It has the object of the place where it is written.
            let around = self.receivers.last().copied();
            given.receiver = match given.receiver {
                Receiver::Nobody => around.unwrap_or_default(),
                own @ (Receiver::Object | Receiver::Class) => own,
            };
        }
        let comment = if given.comment.is_empty() {
            comment
        } else {
            take(&mut given.comment)
        };
        self.enter_body(node, &given, Part::Whole, &comment);
    }

    /// Keeps the name that a function or a class has of its own where it is a value, unless what it
    /// is given to is declared under the same one.
    pub(super) fn keep_own_name(&mut self, node: Node<'t>, id: Option<LocalId>) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let name = self.source.text(name);
        let own = id.and_then(|id| self.facts.declaration(id));
        if own.is_none_or(|own| own.name != name) {
            self.facts.word(name);
        }
    }

    pub(super) fn enter_method(
        &mut self,
        node: Node<'t>,
        around: Option<Node<'t>>,
        comment: &Comment<'t>,
    ) {
        let written = self.modifiers(node);
        let part = match (written.is_getter, written.is_setter) {
            (true, _) => Part::Getter,
            (_, true) => Part::Setter,
            _ if node.kind() != "method_definition" => Part::Signature,
            _ => Part::Whole,
        };
        let kind = match part {
            Part::Getter | Part::Setter => DeclarationKind::Field,
            Part::Whole | Part::Signature => DeclarationKind::Method,
        };
        let name = node.child_by_field_name("name");
        let known = name.and_then(|name| Some((name, self.member_name(name)?)));
        let is_exported = around.is_some_and(|around| self.passes_on.contains(&around.id()));
        let holder = self.holder(around);
        let id = known.and_then(|(node_of_name, (name, at))| {
            if is_exported {
                let kind = match part {
                    Part::Getter | Part::Setter => DeclarationKind::Field,
                    Part::Whole | Part::Signature => DeclarationKind::Function,
                };
                self.offer_declared(name, at);
                return self.declare(New {
                    named: Some(node_of_name),
                    visibility: self.offered(name),
                    ..New::of(node, name, at, kind)
                });
            }
            let (container, shape) = holder?;
            self.declare(New {
                named: Some(node_of_name),
                container: Some(container),
                generics: self.generics(node),
                visibility: written.seen(name),
                replaceable: written.is_replaceable(name, shape),
                is_static: written.is_static || shape == Shape::Object,
                space: self.space(),
                ..New::of(node, name, at, kind)
            })
        });
        if !is_exported {
            self.note_member(id);
        }
        if let (None, Some((_, (name, _)))) = (id, known) {
            self.facts.word(name);
        }
        let is_decorated = self.rebound.is_decorated(node);
        self.rebound.note(id, is_decorated);
        if let Some(id) = id {
            self.held.push(id);
            self.later(node, Opened::Held);
        }
        let receiver = if holder.is_none() {
            Receiver::Nobody
        } else if written.is_static || holder.is_some_and(|(_, shape)| shape == Shape::Object) {
            Receiver::Class
        } else {
            Receiver::Object
        };
        let given = Given {
            id,
            receiver,
            ..Given::default()
        };
        self.enter_body(node, &given, part, comment);
    }

    fn enter_body(&mut self, node: Node<'t>, given: &Given<'t>, part: Part, comment: &Comment<'t>) {
        // What is done in it is done when it runs, and not where it is written.
        self.fork(node, Opened::Maybe, Checks::default(), true);
        self.see_names(node, Reach::Closure);
        for id in self.outline.captured(node) {
            // It may run before any check that stands above it.
            if let Some(own) = self.outline.binding(id) {
                self.scopes.bind(own.name, self.whole.get(&id).cloned());
            }
        }
        let native = node.child_by_field_name("return_type");
        let native = native.map(|own| self.type_at(own));
        let said = self.hear(|source, meaning| comment.parameters(source, meaning));
        let result = self.hear(|source, meaning| comment.result(source, meaning));
        self.functions.push(Frame {
            node: node.id(),
            list: node.child_by_field_name("parameters").map(|own| own.id()),
            id: given.id,
            part,
            has_body: node.child_by_field_name("body").is_some(),
            is_generator: has_token(node, "*"),
            is_async: has_token(node, "async"),
            returned: Vec::new(),
            said: said.into_iter().map(|own| (own.name, own.term)).collect(),
            stated: native.or(result),
            has_result: given.has_result,
            loops: 0,
            losses: self.functions.last().map_or(0, |own| own.losses),
        });
        self.later(node, Opened::Function);
        self.receive(node, given.receiver);
    }

    /// Says what `this` is inside a node.
    pub(super) fn receive(&mut self, node: Node<'t>, receiver: Receiver) {
        self.receivers.push(receiver);
        self.later(node, Opened::Receiver);
    }

    /// Whether a node holds the parameters of the present function. Those of a type of a function
    /// are none of its variables.
    pub(super) fn is_parameter_list(&self, node: Node<'t>) -> bool {
        node.kind() == "formal_parameters"
            && self
                .functions
                .last()
                .is_some_and(|own| own.list == Some(node.id()))
    }

    pub(super) fn leave_parameter(&mut self, left: &mut Left<'t>) {
        let node = left.node;
        let Some(whole) = parameter(node) else {
            return;
        };
        if whole.kind() == "this" {
            return;
        }
        let at = self.source.span(whole);
        // `...rest` stands around the name in both languages.
        let pattern = if whole.kind() == "rest_pattern" {
            first_child(whole).unwrap_or(whole)
        } else {
            whole
        };
        let native = node.child_by_field_name("type").map(|own| {
            let term = self.type_at(own);
            if node.kind() == "optional_parameter" {
                terms::or_null(term, terms::null(at), at)
            } else {
                term
            }
        });
        let default = taken(left, "value").map(|value| terms::inferred(value.term));
        let named = match pattern.kind() {
            "assignment_pattern" => pattern.child_by_field_name("left"),
            _ => Some(pattern),
        };
        let named = named.filter(|own| own.kind() == "identifier");
        let name = named.map_or("_", |own| self.source.text(own));
        let said = self.functions.last().and_then(|own| own.said.get(name));
        let said = said.cloned();
        if let (Some(_), Some(id)) = (&said, self.lookup(name, false)) {
            self.whole.extend(said.clone().map(|said| (id, said)));
            self.stated.insert(id);
        }
        let term = native.or(said).or(default);
        let term = term.unwrap_or_else(|| terms::unknown(at));
        self.declare_property(node, pattern, &term);
        let own = self.functions.last();
        let id = own.filter(|own| own.part != Part::Setter && own.part != Part::Getter);
        let id = id.and_then(|own| own.id);
        if let Some(id) = id.filter(|id| !self.by_signature.contains(id))
            && let Some(own) = self.facts.declaration(id)
        {
            let name = if is_name(name) { name } else { "_" };
            own.parameters.push(Parameter {
                name: name.to_owned(),
                term: term.clone(),
            });
        } else if own_is_setter(self.functions.last())
            && let Some(id) = self.functions.last().and_then(|own| own.id)
            && let Some(own) = self.facts.declaration(id)
            && terms::is_unknown(&own.result)
        {
            own.result = term.clone();
        }
        self.declare_value(pattern, &Value::of(term, at));
    }

    /// Leaves a function, and gives it as a value.
    pub(super) fn leave_function(&mut self, left: &mut Left<'t>) -> Value<'t> {
        let at = self.source.span(left.node);
        let given = taken(left, "body");
        let Some(mut own) = self.functions.pop() else {
            return Value::unknown(at);
        };
        if let Some(given) = given {
            own.returns(given.term);
        }
        let result = match own.stated.take() {
            Some(stated) => stated,
            None => self.found(&mut own, at),
        };
        let generics = self.generics(left.node);
        if let Some(id) = own.id.filter(|_| !own.has_result) {
            let is_first = own.part == Part::Signature && self.by_signature.insert(id);
            let is_told = self.by_signature.contains(&id);
            if let Some(declared) = self.facts.declaration(id) {
                match own.part {
                    Part::Signature if !is_first => {
                        let both = [declared.result.clone(), result.clone()];
                        let all = terms::union(both, at).unwrap_or_else(|| terms::unknown(at));
                        // What a call writes stands for the parameters of the one that it means.
                        let is_mixed = terms::names_parameter(&all)
                            && (declared.generics != generics
                                || declared.result.origin == Origin::Assumed);
                        declared.result = if is_mixed { terms::assumed(all) } else { all };
                    }
                    // Whoever calls it sees the signatures, and not the code behind them.
                    Part::Whole if is_told => {}
                    Part::Setter => {}
                    Part::Whole | Part::Signature | Part::Getter => {
                        declared.result = result.clone();
                    }
                }
            }
        }
        // It is still the innermost one until everything that it opened has ended.
        self.functions.push(own);
        Value {
            called: Some(result.clone()),
            ..Value::of(terms::function(result, at, Origin::Declared), at)
        }
    }

    /// What a function gives by its text, when nobody states it.
    fn found(&self, own: &mut Frame<'t>, at: Span) -> Term {
        if own.is_generator || !own.has_body {
            return terms::unknown(at);
        }
        let returned = take(&mut own.returned);
        let all = terms::union(returned, at).unwrap_or_else(|| terms::null(at));
        terms::inferred(if own.is_async {
            terms::promise_of(self.awaited(all, at), at)
        } else {
            all
        })
    }

    /// A parameter of a constructor with a word such as `private` before it is a field too.
    fn declare_property(&mut self, node: Node<'t>, name: Node<'t>, term: &Term) {
        let written = self.modifiers(node);
        if !written.is_property {
            return;
        }
        let Some(class) = self.classes.last_mut() else {
            return;
        };
        let (text, container, shape) = (self.source.text(name), class.id, class.shape);
        class.names.insert((false, text));
        self.declare(New {
            named: Some(name),
            container,
            result: Some(term.clone()),
            visibility: written.seen(text),
            replaceable: written.is_replaceable(text, shape),
            space: self.space(),
            ..New::of(node, text, self.source.span(name), DeclarationKind::Field)
        });
    }
}

fn own_is_setter(own: Option<&Frame<'_>>) -> bool {
    own.is_some_and(|own| own.part == Part::Setter)
}
