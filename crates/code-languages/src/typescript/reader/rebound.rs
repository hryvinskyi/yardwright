//! What may stand under the name of a declaration in place of what is declared: the file gives the
//! name another value, or a decorator stands on it.

use std::collections::HashSet;
use std::mem::take;

use tree_sitter::Node;
use yw_code_model::facts::{DeclarationKind, LocalId, NameGround};
use yw_code_model::terms::{Call, Callee, TermKind};

use super::Reader;
use super::functions::Receiver;
use crate::typescript::passing::Gift;
use crate::typescript::written::{Holds, child_of, holds, inner};

/// A function that a type or an object holds.
struct Member<'k> {
    id: LocalId,
    of: LocalId,
    /// The name of what holds it.
    owner: String,
    name: &'k str,
}

/// What the file does to names on the way through its text.
#[derive(Debug, Default)]
pub(super) struct Rebound {
    /// The declarations that are met with it themselves.
    own: HashSet<LocalId>,
    /// The members that a type gives another value to in its own code.
    within: HashSet<(LocalId, String)>,
    /// The members of a type that is known by its name; none for those that only a run tells.
    of_type: HashSet<(String, Option<String>)>,
    /// The members that are put into the prototype of a class which nobody tells, or that a type
    /// has from another one.
    of_prototype: HashSet<String>,
    /// The members of objects that nothing is known of.
    of_unknown: HashSet<String>,
    /// The functions that stand in a member as a value does.
    loose: HashSet<LocalId>,
    /// Whether a decorator stands right before this place.
    is_decorated: bool,
}

impl Rebound {
    /// Notes that the name of a declaration may stand for something else.
    pub(super) fn note(&mut self, id: Option<LocalId>, is_rebound: bool) {
        self.own.extend(id.filter(|_| is_rebound));
    }

    /// Notes a function that a member holds as a value.
    pub(super) fn note_loose(&mut self, id: Option<LocalId>) {
        self.loose.extend(id);
    }

    /// Notes a decorator that stands before what it decorates, and not in it.
    pub(super) const fn decorate_next(&mut self) {
        self.is_decorated = true;
    }

    /// Whether a decorator stands on a node that the walk has just come to.
    pub(super) fn is_decorated(&mut self, node: Node<'_>) -> bool {
        take(&mut self.is_decorated) || child_of(node, &["decorator"]).is_some()
    }

    /// Finds the members that something was done to by their names.
    fn settle(&mut self, members: &[Member<'_>]) {
        let of_type = take(&mut self.of_type);
        let of_type: HashSet<(&str, Option<&str>)> = of_type
            .iter()
            .map(|(owner, name)| (owner.as_str(), name.as_deref()))
            .collect();
        let held: HashSet<(&str, &str)> = members
            .iter()
            .map(|own| (own.owner.as_str(), own.name))
            .collect();
        // What a type does not hold itself it has from another one.
        let inherited = of_type.iter().filter_map(|(owner, name)| {
            let name = (*name)?;
            (!held.contains(&(owner, name))).then(|| name.to_owned())
        });
        self.of_prototype.extend(inherited);
        for own in members {
            let owner = own.owner.as_str();
            let is_loose = self.loose.contains(&own.id);
            if of_type.contains(&(owner, Some(own.name)))
                || of_type.contains(&(owner, None))
                || self.of_prototype.contains(own.name)
                || self.within.contains(&(own.of, own.name.to_owned()))
                || (is_loose && self.of_unknown.contains(own.name))
            {
                self.own.insert(own.id);
            }
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// Notes that code gives another value to a member of an object. Without a name it may be any.
    pub(super) fn replace(&mut self, object: Option<Node<'t>>, name: Option<&str>) {
        let object = object.map(|object| inner(object, self.source));
        if object.is_some_and(|object| self.is_this(object))
            && let Some(class) = self.classes.last().and_then(|class| class.id)
        {
            let own = name.map(|name| (class, name.to_owned()));
            self.rebound.within.extend(own);
            return;
        }
        let is_prototype = object.is_some_and(|object| self.is_prototype(object));
        let owner = if is_prototype {
            object.and_then(|object| object.child_by_field_name("object"))
        } else {
            object
        };
        let owner = owner.and_then(|owner| self.owner_in_file(owner));
        let name = name.map(str::to_owned);
        if let Some(owner) = owner {
            self.rebound.of_type.insert((owner, name));
        } else if is_prototype {
            self.rebound.of_prototype.extend(name);
        } else {
            self.rebound.of_unknown.extend(name);
        }
    }

    /// The same for what a call puts into a class or into its prototype. An object that takes over
    /// what it is given is left out: that brings data.
    pub(super) fn replace_by_gifts(&mut self, object: Node<'t>, gifts: &[Gift<'t>]) {
        for gift in gifts {
            if let Gift::One(name, value) = gift
                && value.is_none_or(|value| {
                    matches!(holds(value), Some(Holds::Function | Holds::Class))
                })
                && let Some((name, _)) = self.member_name(*name)
            {
                // No declaration holds it.
                self.facts.word(name);
            }
        }
        if !self.is_class_or_prototype(object) {
            return;
        }
        for gift in gifts {
            match gift {
                Gift::One(name, _) => {
                    let name = self.member_name(*name).map(|(name, _)| name);
                    self.replace(Some(object), name);
                }
                Gift::Members(all) => {
                    let mut cursor = all.walk();
                    for own in all.named_children(&mut cursor) {
                        if own.is_extra() {
                            continue;
                        }
                        let key = own.child_by_field_name("key");
                        let key = key.or_else(|| own.child_by_field_name("name"));
                        let name = self.member_name(key.unwrap_or(own)).map(|(name, _)| name);
                        self.replace(Some(object), name);
                    }
                }
                Gift::Module(_) | Gift::Any(_) => self.replace(Some(object), None),
            }
        }
    }

    /// The same for `x[name] = …`.
    pub(super) fn put_by_index(&mut self, target: Node<'t>) {
        let object = target.child_by_field_name("object");
        if object.is_some_and(|object| self.is_class_or_prototype(object)) {
            // Any other index is a value, which only a run tells.
            let index = target.child_by_field_name("index");
            let index = index.filter(|index| index.kind() == "string");
            let name = index.and_then(|index| self.member_name(index));
            self.replace(object, name.map(|(name, _)| name));
        }
    }

    fn is_class_or_prototype(&self, object: Node<'t>) -> bool {
        if object.kind() != "identifier" {
            return self.is_prototype(object);
        }
        let id = self.lookup(self.source.text(object), false);
        let own = id.and_then(|id| self.outline.binding(id));
        own.is_some_and(|own| own.is_class(self.source))
    }

    fn is_prototype(&self, object: Node<'t>) -> bool {
        let last = object.child_by_field_name("property");
        last.is_some_and(|last| self.source.text(last) == "prototype")
    }

    /// The name of the type that an object is of, or that it is, when the file declares it.
    fn owner_in_file(&self, object: Node<'t>) -> Option<String> {
        if object.kind() != "identifier" {
            return None;
        }
        let id = self.lookup(self.source.text(object), false)?;
        let term = self.term_of(id, self.source.span(object))?;
        let mut of = &term;
        while let TermKind::Class(inner) = &of.kind {
            of = inner;
        }
        let (TermKind::Named { path, .. }
        | TermKind::ValueOf(path)
        | TermKind::ResultOf(Call {
            callee: Callee::Path(path),
            ..
        })) = &of.kind
        else {
            return None;
        };
        let own = path.candidates.first()?;
        (own.ground == NameGround::SameFile).then(|| own.name.clone())
    }

    /// Whether an assignment gives a member the function that it has already, bound to an object. It
    /// is still the same one, for whichever object it is called.
    pub(super) fn is_bound_again(&self, target: Node<'t>, value: Node<'t>) -> bool {
        self.bound_member(value)
            .is_some_and(|own| self.are_same_member(target, own))
    }

    /// `x.name` in `x.name.bind(…)`.
    fn bound_member(&self, value: Node<'t>) -> Option<Node<'t>> {
        let call = inner(value, self.source);
        let bind = call.child_by_field_name("function")?;
        let name = bind.child_by_field_name("property")?;
        let own = inner(bind.child_by_field_name("object")?, self.source);
        (self.source.text(name) == "bind").then_some(own)
    }

    fn are_same_member(&self, one: Node<'t>, other: Node<'t>) -> bool {
        let name = |own: Node<'t>| {
            let name = own.child_by_field_name("property")?;
            self.member_name(name).map(|(name, _)| name)
        };
        let object = |own: Node<'t>| own.child_by_field_name("object");
        let ((Some(first), Some(second)), Some((own, others))) =
            ((object(one), object(other)), name(one).zip(name(other)))
        else {
            return false;
        };
        own == others
            && (self.is_this(first) && self.is_this(second)
                || is_plain(first) && self.source.text(first) == self.source.text(second))
    }

    /// Whether an expression is the present object, also under a name of its own.
    fn is_this(&self, object: Node<'t>) -> bool {
        match object.kind() {
            "this" => self.receivers.last() != Some(&Receiver::Nobody),
            "identifier" => {
                let id = self.lookup(self.source.text(object), false);
                let term = id.and_then(|id| self.term_of(id, self.source.span(object)));
                term.is_some_and(|term| {
                    let own = if let TermKind::Class(of) = &term.kind {
                        &of.kind
                    } else {
                        &term.kind
                    };
                    *own == TermKind::This
                })
            }
            _ => false,
        }
    }

    /// Tells the declarations whose name may stand for something else, when all of the file is read.
    pub(super) fn tell_rebound(&mut self) {
        let mut members = Vec::new();
        for (key, id) in &self.keys {
            let own = self.facts.declaration(*id);
            let is_method = own.is_some_and(|own| own.kind == DeclarationKind::Method);
            let (container, name) = key.member();
            let owner = container.and_then(|own| self.facts.declaration(own));
            if let (true, Some(owner)) = (is_method, owner) {
                members.push(Member {
                    id: *id,
                    of: owner.id,
                    owner: owner.name.clone(),
                    name,
                });
            }
        }
        self.rebound.settle(&members);
        for id in &self.rebound.own {
            if let Some(own) = self.facts.declaration(*id) {
                own.rebound = true;
            }
        }
    }
}

/// Whether an expression names the same thing wherever it stands: a name, or members of one.
fn is_plain(node: Node<'_>) -> bool {
    let mut node = node;
    while node.kind() == "member_expression" {
        let Some(object) = node.child_by_field_name("object") else {
            return false;
        };
        node = object;
    }
    matches!(node.kind(), "identifier" | "this")
}
