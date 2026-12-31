//! Attributes that are given values, and what that leaves of what they were declared as.

use tree_sitter::Node;
use yw_code_model::facts::{NameGround, NamePath, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Call, Callee, Term, TermKind};

use super::super::terms;
use super::super::written::parts;
use super::Reader;
use super::classes::FieldTypes;
use super::names::Meaning;
use super::values::operated;

/// How many classes above one are looked at for a method that is given another value.
const MOST_BASES: usize = 64;

impl<'t> Reader<'t, '_> {
    /// An attribute that is given a value.
    pub(super) fn write_attribute(
        &mut self,
        node: Node<'t>,
        value: Option<Term>,
        annotation: Option<Term>,
        is_annotated: bool,
    ) {
        self.forget_checks();
        let Some(owner) = self.owners.remove(&node.id()) else {
            return;
        };
        let (Some(object), Some(attribute)) = (
            node.child_by_field_name("object"),
            node.child_by_field_name("attribute"),
        ) else {
            return;
        };
        let name = self.source.text(attribute);
        let at = self.source.span(attribute);
        let is_own = self.is_receiver(object);
        if !is_own && self.is_patched(&owner.term, name) {
            self.gap(GapReason::DynamicRegistration, self.source.span(node));
            return;
        }
        // What the constructor gives the object stands beside what its class has of the name, and
        // hides it from that object only.
        let is_given_to_object = is_own
            && value.is_some()
            && self.frames.last().is_some_and(|frame| frame.is_constructor)
            && self
                .classes
                .last()
                .is_some_and(|class| class.given.contains(name));
        if is_own {
            let place = self.source.text(node);
            self.hold(place, name, value, annotation, is_annotated, at);
        }
        if !is_given_to_object {
            self.doubt_written(object, &owner.term, name);
        }
        let target = Target::Member {
            receiver: owner.term,
            name: name.to_owned(),
        };
        self.refer(ReferenceRole::Field, name, target, at);
    }

    /// Takes over what an attribute of the object of a method is given; none when it is taken
    /// away or only stated.
    pub(super) fn hold(
        &mut self,
        place: &str,
        name: &'t str,
        value: Option<Term>,
        annotation: Option<Term>,
        is_annotated: bool,
        at: Span,
    ) {
        if self.is_checked(place) {
            let term = value.clone().unwrap_or_else(|| terms::unknown(at));
            self.scopes.assign(place, term);
        }
        if let Some(class) = self.classes.last_mut() {
            let types = class.types.entry(name).or_default();
            types.annotated = annotation.or_else(|| types.annotated.take());
            if let Some(value) = value {
                types.write(value, is_annotated);
            }
        }
    }

    /// `self.name += value`, by which the attribute holds what the operator makes of it. Of another
    /// object the attribute is only read.
    pub(super) fn augment_member(
        &mut self,
        statement: Node<'t>,
        target: Node<'t>,
        mut parts: Vec<Term>,
    ) {
        let object = target.child_by_field_name("object");
        let attribute = target.child_by_field_name("attribute");
        let (Some(object), Some(attribute)) = (object, attribute) else {
            return;
        };
        if !self.is_receiver(object) {
            return;
        }
        let name = self.source.text(attribute);
        let at = self.source.span(statement);
        // Read from the object, it is what the class was given for it up to here.
        let held = self.classes.last().and_then(|class| class.types.get(name));
        if let (Some(read), Some(held)) = (
            parts.first_mut(),
            held.and_then(FieldTypes::of_the_language),
        ) && !terms::is_of_the_language(read)
        {
            *read = held;
        }
        let made = operated(statement, &parts, at).term;
        let place = self.source.text(target);
        self.hold(place, name, Some(made), None, false, at);
        self.doubt(&terms::stated(TermKind::This, at), name);
    }

    /// Whether an expression is the name by which the present method names its object.
    pub(super) fn is_receiver(&self, object: Node<'_>) -> bool {
        let frame = self.frames.last();
        let receiver = frame.and_then(|frame| frame.receiver);
        object.kind() == "identifier" && receiver == Some(self.source.text(object))
    }

    /// Keeps what is written into a member of what an expression gives.
    pub(super) fn doubt_written(&mut self, object: Node<'t>, owner: &Term, name: &str) {
        if self.is_class_of_receiver(object) {
            let at = self.source.span(object);
            let this = terms::stated(TermKind::This, at);
            self.doubt(&terms::class(this), name);
        } else {
            self.doubt(owner, name);
        }
    }

    /// Whether an expression gives the class of the object of the present method.
    fn is_class_of_receiver(&self, object: Node<'t>) -> bool {
        match object.kind() {
            "attribute" => {
                let of = object.child_by_field_name("object");
                let attribute = object.child_by_field_name("attribute");
                of.is_some_and(|of| self.is_receiver(of))
                    && attribute.is_some_and(|one| self.source.text(one) == "__class__")
            }
            "call" => {
                let function = object.child_by_field_name("function");
                let is_type = function.is_some_and(|function| {
                    self.source.text(function) == "type"
                        && matches!(
                            self.meaning("type", function.start_byte()),
                            Meaning::Builtin
                        )
                });
                let arguments = object.child_by_field_name("arguments").map(parts);
                is_type && matches!(arguments.as_deref(), Some([one]) if self.is_receiver(*one))
            }
            _ => false,
        }
    }

    /// Keeps that a member of a class of this file may stand for something else.
    pub(super) fn doubt(&mut self, owner: &Term, name: &str) {
        let through_the_class = matches!(owner.kind, TermKind::Class(_) | TermKind::ValueOf(_));
        let mut term = owner;
        while let TermKind::Class(of) = &term.kind {
            term = of;
        }
        let mut waiting: Vec<String> = match &term.kind {
            TermKind::This => {
                let class = self.classes.last();
                class
                    .map(|class| class.name.to_owned())
                    .into_iter()
                    .collect()
            }
            TermKind::Named { path, .. }
            | TermKind::ResultOf(Call {
                callee: Callee::Path(path),
                ..
            })
            | TermKind::ValueOf(path) => own_names(path),
            TermKind::Unknown(_)
            | TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::Parameter { .. }
            | TermKind::Parent
            | TermKind::Class(_)
            | TermKind::Function { .. }
            | TermKind::ResultOf(Call {
                callee: Callee::Member { .. },
                ..
            })
            | TermKind::Member { .. }
            | TermKind::Element(_)
            | TermKind::Place { .. }
            | TermKind::Awaited(_)
            | TermKind::Union(_)
            | TermKind::Without { .. }
            | TermKind::Only { .. }
            | TermKind::AsContract { .. } => return,
        };
        let mut seen = 0;
        while let Some(class) = waiting.pop() {
            seen += 1;
            let key = (class.clone(), name.to_owned());
            let known = self.doubts.get(&key);
            if seen > MOST_BASES || known.is_some_and(|known| *known || !through_the_class) {
                continue;
            }
            self.doubts.insert(key, through_the_class);
            let bases = self.outline.bases_of(&class).iter();
            waiting.extend(bases.map(|base| (*base).to_owned()));
        }
    }

    /// Learns which attributes of what other files declare are given other values.
    pub(super) fn find_patches(&mut self) {
        let root = self.blocks.first();
        let Some(root) = root.and_then(|root| self.outline.block(*root)) else {
            return;
        };
        for (owner, attributes) in &self.outline.patched {
            let own = root.bindings.get(owner).into_iter();
            for import in own.flat_map(|own| &own.imports) {
                let Some(from) = &import.from else {
                    continue;
                };
                for attribute in attributes {
                    let owner = import.name.to_owned();
                    let patched = (from.clone(), owner, (*attribute).to_owned());
                    self.patched.insert(patched);
                }
            }
        }
    }

    /// Whether an attribute of what a type is of is given another value in this file.
    pub(super) fn is_patched(&self, owner: &Term, name: &str) -> bool {
        if self.patched.is_empty() {
            return false;
        }
        let path: Option<&NamePath> = match &owner.kind {
            TermKind::Named { path, .. }
            | TermKind::ResultOf(Call {
                callee: Callee::Path(path),
                ..
            })
            | TermKind::ValueOf(path) => Some(path),
            TermKind::Unknown(_)
            | TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::Parameter { .. }
            | TermKind::This
            | TermKind::Parent
            | TermKind::Class(_)
            | TermKind::Function { .. }
            | TermKind::ResultOf(Call {
                callee: Callee::Member { .. },
                ..
            })
            | TermKind::Member { .. }
            | TermKind::Element(_)
            | TermKind::Place { .. }
            | TermKind::Awaited(_)
            | TermKind::Union(_)
            | TermKind::Without { .. }
            | TermKind::Only { .. }
            | TermKind::AsContract { .. } => None,
        };
        let candidates = path.into_iter().flat_map(|path| &path.candidates);
        let mut patched = candidates.map(|candidate| {
            let module = candidate.module.clone();
            (module, candidate.name.clone(), name.to_owned())
        });
        patched.any(|one| self.patched.contains(&one))
    }
}

/// The classes of this file that a name may stand for.
fn own_names(path: &NamePath) -> Vec<String> {
    let own = path.candidates.iter();
    own.filter(|candidate| candidate.ground == NameGround::SameFile)
        .map(|candidate| candidate.name.clone())
        .collect()
}
