//! Variables: what each is given, and what it is where it is read.

use tree_sitter::Node;
use yw_code_model::facts::{
    DeclarationKind, Local, LocalId, NamePath, ReferenceRole, Supertype, SupertypeRole, Target,
    Visibility,
};
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::flow::{MOST_LOSSES, Opened};
use super::functions::Receiver;
use super::items::New;
use super::names::{Within, nowhere};
use super::values::{Listed, Value, taken};
use super::{Given, Left, Reader, terms};
use crate::parts::digests::Portion;
use crate::parts::limits::is_name;
use crate::parts::walk::Way;
use crate::typescript::comments::Comment;
use crate::typescript::outline::{Binding, BindingId, Kind};
use crate::typescript::written::{
    Holds, first_child, inner, module_taken, named_children, names_in, satisfied,
};

/// Something that a target is given.
#[derive(Debug, Clone)]
struct Share {
    term: Term,
    /// What calling it gives.
    called: Option<Term>,
    listed: Option<Listed>,
    within: Option<Within>,
}

impl Share {
    const fn of(term: Term) -> Self {
        Self {
            term,
            called: None,
            listed: None,
            within: None,
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// Whether what the present function does to a variable tells what it is.
    pub(super) fn is_in_sight(&self, own: &Binding<'t>) -> bool {
        let is_lost = self
            .functions
            .last()
            .is_none_or(|function| function.losses > MOST_LOSSES);
        // Another function may run before or after any change.
        let is_changed_elsewhere =
            own.is_shared || (own.is_changed && own.depth != self.functions.len());
        !is_lost && !is_changed_elsewhere
    }

    pub(super) fn type_of_variable(&self, id: BindingId, at: Span) -> Term {
        let Some(own) = self.outline.binding(id) else {
            return terms::unknown(at);
        };
        let renewed = self.renewed.get(own.name);
        let is_renewed = renewed
            .is_some_and(|rest| usize::try_from(at.start).is_ok_and(|start| rest.contains(&start)));
        let known = if self.is_in_sight(own) && !is_renewed {
            self.scopes.get(own.name)
        } else {
            self.whole.get(&id).filter(|_| self.stated.contains(&id))
        };
        known.cloned().unwrap_or_else(|| terms::unknown(at))
    }

    /// Notes where a target reads a variable that it has given a value itself, as `[x, x.y] = …`
    /// does. The value is known only when all of the target is read.
    pub(super) fn renew(&mut self, node: Node<'t>) {
        let left = node.child_by_field_name("left");
        let Some(left) = left.map(|left| inner(left, self.source)) else {
            return;
        };
        // Of a name that stands there twice the first place counts.
        for own in names_in(left).into_iter().rev() {
            let rest = own.end_byte()..left.end_byte();
            self.renewed.insert(self.source.text(own), rest);
        }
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

    pub(super) fn enter_variable(
        &mut self,
        node: Node<'t>,
        around: Option<Node<'t>>,
        comment: Comment<'t>,
    ) -> Way<'t> {
        let Some(name) = node.child_by_field_name("name") else {
            return Way::Into;
        };
        let value = node.child_by_field_name("value");
        if let Some(module) = value.and_then(|value| module_taken(value, self.source)) {
            self.take_required(node, name, module);
            return Way::Past;
        }
        if name.kind() != "identifier" {
            for own in names_in(name) {
                self.declare_constant(node, own, around);
            }
            return Way::Into;
        }
        let Some(id) = self.lookup(self.source.text(name), false) else {
            return Way::Into;
        };
        if let Some(said) = self.hear(|source, meaning| comment.stated(source, meaning)) {
            self.scopes.assign(self.source.text(name), said.clone());
            self.whole.insert(id, said);
            self.stated.insert(id);
        }
        let outline = self.outline;
        let Some(own) = outline.binding(id) else {
            return Way::Into;
        };
        let held = own.holds(self.source);
        let value = value.map(|value| inner(value, self.source));
        if !own.is_item {
            if matches!(held, Some(Holds::Function | Holds::Class)) {
                self.facts.word(own.name);
            }
            if let (Some(Holds::Function), Some(value)) = (held, value) {
                let given = Given {
                    comment,
                    ..Given::default()
                };
                self.given.insert(value.id(), given);
            }
            return Way::Into;
        }
        let Some((held, value)) = held.zip(value) else {
            self.declare_constant(node, name, around);
            self.hold_constant(node, id);
            return Way::Into;
        };
        let stated = self.whole.get(&id).filter(|_| self.stated.contains(&id));
        let stated = stated.cloned();
        let kind = match held {
            Holds::Function => DeclarationKind::Function,
            Holds::Class | Holds::Object => DeclarationKind::Type,
        };
        // Where a type says what calling it gives, that counts.
        let result = stated.as_ref().and_then(|term| {
            let TermKind::Function { result } = &term.kind else {
                return None;
            };
            Some((**result).clone())
        });
        let has_result = result.is_some();
        // The parameters are those of whatever says the result.
        let generics = if has_result {
            let annotation = own.annotation.and_then(first_child);
            annotation.map_or_else(Vec::new, |own| self.generics(own))
        } else {
            self.generics(value)
        };
        let declared = self.declare(New {
            named: Some(name),
            extent: Some(self.source.span(statement(node, around))),
            generics,
            result,
            space: own.space,
            visibility: seen(own),
            ..New::of(node, self.source.text(name), self.source.span(name), kind)
        });
        self.rebound.note(declared, own.is_changed);
        self.constants
            .extend(declared.map(|declared| (id, declared)));
        self.hold_constant(node, id);
        self.given.insert(
            value.id(),
            Given {
                id: declared,
                comment,
                has_result,
                receiver: Receiver::Nobody,
            },
        );
        if held == Holds::Object {
            let annotation = own.annotation.and_then(first_child);
            let whole = node.child_by_field_name("value").and_then(satisfied);
            for own in [annotation, whole].into_iter().flatten() {
                self.stand_under(declared, own, SupertypeRole::Implements);
            }
        }
        Way::Into
    }

    /// Notes a type that a declaration stands under.
    pub(super) fn stand_under(&mut self, id: Option<LocalId>, node: Node<'t>, role: SupertypeRole) {
        let known = self.path_of_supertype(node);
        let (path, at) = known.unwrap_or_else(|| {
            let written = self.source.text(node);
            (nowhere(written), node)
        });
        self.add_supertype(id, role, path, at);
    }

    pub(super) fn add_supertype(
        &mut self,
        id: Option<LocalId>,
        role: SupertypeRole,
        path: NamePath,
        at: Node<'t>,
    ) {
        let site = self.source.site(self.source.span(at));
        if let (Some(site), Some(own)) = (site, id.and_then(|id| self.facts.declaration(id))) {
            own.supertypes.push(Supertype { role, path, site });
        }
    }

    fn hold_constant(&mut self, node: Node<'t>, id: BindingId) {
        if let Some(own) = self.constants.get(&id) {
            self.held.push(*own);
            self.later(node, Opened::Held);
        }
    }

    /// Declares a variable that is there for the whole file or namespace.
    fn declare_constant(&mut self, node: Node<'t>, name: Node<'t>, around: Option<Node<'t>>) {
        let text = self.source.text(name);
        let outline = self.outline;
        let id = self.lookup(text, false);
        let Some((id, own)) = id.and_then(|id| Some((id, outline.binding(id)?))) else {
            return;
        };
        if !own.is_item || !matches!(own.kind, Kind::Variable) {
            return;
        }
        let is_whole = node.child_by_field_name("name") == Some(name);
        let stated = self.whole.get(&id).filter(|_| self.stated.contains(&id));
        let declared = self.declare(New {
            named: is_whole.then_some(name),
            extent: Some(self.source.span(statement(node, around))),
            result: stated.cloned(),
            space: own.space,
            visibility: seen(own),
            ..New::of(
                node,
                text,
                self.source.span(name),
                DeclarationKind::Constant,
            )
        });
        let value = node.child_by_field_name("value");
        if let Some(value) = value {
            self.mark(value, Portion::Body);
        }
        self.constants
            .extend(declared.map(|declared| (id, declared)));
    }

    pub(super) fn leave_variable(&mut self, left: &mut Left<'t>) {
        let Some(name) = left.node.child_by_field_name("name") else {
            return;
        };
        let value = taken(left, "value");
        if name.kind() == "identifier"
            && let Some(id) = self.lookup(self.source.text(name), false)
            && let Some(own) = self.outline.binding(id)
        {
            if own.is_item && !own.is_changed && own.holds(self.source).is_some() {
                // It was declared as what it holds, and never holds anything else.
                return;
            }
            if value.is_none() && !own.is_item {
                let at = self.source.span(name);
                let term = self.type_of_variable(id, at);
                self.tell(own.name, at, &term);
            }
        }
        if let Some(value) = value {
            self.declare_value(name, &value);
        }
    }

    /// Gives a value to what is declared with it.
    pub(super) fn declare_value(&mut self, target: Node<'t>, value: &Value<'t>) {
        self.share(target, value, true);
    }

    /// Gives a value to whatever stands for it.
    pub(super) fn assign_to(&mut self, target: Node<'t>, value: &Value<'t>) {
        self.share(target, value, false);
    }

    /// Takes a value apart as a pattern does, and gives each variable its part.
    fn share(&mut self, target: Node<'t>, value: &Value<'t>, is_declared: bool) {
        let whole = Share {
            term: value.term.clone(),
            called: value.called.clone(),
            listed: value.listed.clone(),
            within: value.within.clone(),
        };
        let mut waiting = vec![(target, whole)];
        while let Some((node, own)) = waiting.pop() {
            match node.kind() {
                "identifier" | "shorthand_property_identifier_pattern" => {
                    self.give(node, own, is_declared);
                }
                "parenthesized_expression"
                | "non_null_expression"
                | "as_expression"
                | "satisfies_expression" => {
                    waiting.extend(first_child(node).map(|inner| (inner, own)));
                }
                "assignment_pattern" | "object_assignment_pattern" => {
                    let own = self.with_default(node, own.term);
                    let inner = node.child_by_field_name("left");
                    waiting.extend(inner.map(|inner| (inner, own)));
                }
                "object_pattern" => {
                    let parts = self.take_members(node, &own);
                    waiting.extend(parts.into_iter().rev());
                }
                "array_pattern" => {
                    let parts = self.take_places(node, &own);
                    waiting.extend(parts.into_iter().rev());
                }
                "member_expression" => self.put(node, own.term),
                "subscript_expression" => self.put_by_index(node),
                _ => {}
            }
        }
    }

    /// A part of a pattern has a value of its own for when nothing is given for it.
    fn with_default(&mut self, node: Node<'t>, term: Term) -> Share {
        let at = self.source.span(node);
        let default = self.defaults.remove(&node.id());
        Share::of(match default {
            Some(default) if !terms::is_unknown(&term) => {
                terms::union([term, default], at).unwrap_or_else(|| terms::unknown(at))
            }
            _ => term,
        })
    }

    /// `{ a, b: c, ...rest }`.
    fn take_members(&mut self, pattern: Node<'t>, of: &Share) -> Vec<(Node<'t>, Share)> {
        let mut found = Vec::new();
        for child in named_children(pattern) {
            let (key, target) = match child.kind() {
                "pair_pattern" => (
                    child.child_by_field_name("key"),
                    child.child_by_field_name("value"),
                ),
                "object_assignment_pattern" => (child.child_by_field_name("left"), Some(child)),
                "rest_pattern" => (None, first_child(child)),
                _ => (Some(child), Some(child)),
            };
            let Some(target) = target else { continue };
            let at = self.source.span(target);
            let Some((name, place)) = key.and_then(|key| self.member_name(key)) else {
                found.push((target, Share::of(terms::unknown(at))));
                continue;
            };
            let within = of.within.as_ref();
            let within = within.filter(|within| self.is_within(within, false, name));
            let share = if let Some(within) = within {
                let own = self.read_from(within, name, (at, place), ReferenceRole::Value, None);
                Share {
                    term: own.term,
                    called: own.called,
                    listed: None,
                    within: own.within,
                }
            } else {
                let goes_to = Target::Member {
                    receiver: of.term.clone(),
                    name: name.to_owned(),
                };
                self.refer(ReferenceRole::Value, name, goes_to, place);
                Share::of(terms::member(of.term.clone(), name, at))
            };
            found.push((target, share));
        }
        found
    }

    /// `[a, , b, ...rest]`.
    fn take_places(&self, pattern: Node<'t>, of: &Share) -> Vec<(Node<'t>, Share)> {
        let mut found = Vec::new();
        let mut index = 0_usize;
        let mut cursor = pattern.walk();
        for child in pattern.children(&mut cursor) {
            if child.kind() == "," {
                index += 1;
            }
            if !child.is_named() || child.is_extra() {
                continue;
            }
            let at = self.source.span(child);
            let is_rest = child.kind() == "rest_pattern";
            let term = match &of.listed {
                Some(list) if is_rest => list.from(index, at),
                Some(list) => list.at(index),
                None if is_rest => Some(terms::element(&of.term, at)),
                None => Some(terms::at_index(&of.term, index, at)),
            };
            let term = term.unwrap_or_else(|| terms::unknown(at));
            if is_rest {
                let rest = Share::of(terms::array_of(term, at));
                found.extend(first_child(child).map(|own| (own, rest)));
            } else {
                found.push((child, Share::of(term)));
            }
        }
        found
    }

    /// Gives a variable a value.
    fn give(&mut self, node: Node<'t>, own: Share, is_declared: bool) {
        let (name, at) = (self.source.text(node), self.source.span(node));
        let outline = self.outline;
        let id = self.lookup(name, false);
        let Some((id, binding)) = id.and_then(|id| Some((id, outline.binding(id)?))) else {
            return;
        };
        if !matches!(binding.kind, Kind::Variable) {
            return;
        }
        let is_stated = self.stated.contains(&id);
        let stated = self.whole.get(&id).filter(|_| is_stated).cloned();
        let term = match stated {
            Some(stated) => stated,
            None if self.is_in_sight(binding) => own.term,
            None => terms::unknown(at),
        };
        // Where nothing is known has no part in what a variable is, or one would be many.
        let term = if let TermKind::Unknown(reason) = term.kind {
            Term::unknown(reason, None)
        } else {
            term
        };
        self.scopes.assign(name, term.clone());
        self.changed.insert(name, node.start_byte());
        if is_declared && !binding.is_changed {
            self.called
                .extend(own.called.filter(|_| !is_stated).map(|called| (id, called)));
            self.whole.insert(id, term.clone());
        }
        if !binding.is_item {
            self.tell(name, at, &term);
        } else if is_declared
            && !is_stated
            && let Some(own) = self.constants.get(&id)
            && let Some(own) = self.facts.declaration(*own)
            && own.kind == DeclarationKind::Constant
        {
            // Any code of the file may give another value to one that is changed.
            own.result = if binding.is_changed {
                terms::unknown(at)
            } else {
                term
            };
        }
    }

    /// An assignment, which is a value too.
    pub(super) fn assigned(&mut self, node: Node<'t>, value: Value<'t>) -> Value<'t> {
        let Some(target) = node.child_by_field_name("left") else {
            return value;
        };
        let given = node.child_by_field_name("right");
        if !given.is_some_and(|given| self.is_bound_again(target, given)) {
            self.assign_to(target, &value);
        }
        let name = (target.kind() == "identifier").then(|| self.source.text(target));
        let own = name.and_then(|name| self.outline.binding(self.lookup(name, false)?));
        let place = name.filter(|_| own.is_some_and(|own| matches!(own.kind, Kind::Variable)));
        Value { place, ..value }
    }
}

/// Whether other files see a variable.
pub(super) fn seen(own: &Binding<'_>) -> Visibility {
    if own.is_exported {
        Visibility::Public
    } else {
        Visibility::Private
    }
}

/// The statement of a declaration, when it declares nothing else.
fn statement<'t>(node: Node<'t>, around: Option<Node<'t>>) -> Node<'t> {
    around
        .filter(|around| named_children(*around).len() == 1)
        .unwrap_or(node)
}
