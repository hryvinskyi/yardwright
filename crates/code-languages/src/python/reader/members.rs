//! Attributes that are given values, and what that leaves of what they were declared as.

use tree_sitter::Node;
use yw_code_model::facts::{NameGround, NamePath, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Call, Callee, MOST_TERM_NODES, Origin, Term, TermKind};

use super::super::terms;
use super::super::written::parts;
use super::Reader;
use super::classes::FieldTypes;
use super::names::Meaning;
use super::values::operated;

/// How many classes above one are looked at for a method that is given another value.
const MOST_BASES: usize = 64;

/// The types that an attribute of the object of a method may be of beside what its class gives it.
#[derive(Default)]
pub(super) struct CheckedTypes {
    /// Those that the method checked it for.
    checked_for: Vec<Term>,
    /// Those of what the method gave it since the first check.
    given: Vec<Term>,
}

impl CheckedTypes {
    pub(super) fn check(&mut self, term: Term) {
        add_type(&mut self.checked_for, terms::assumed(term));
    }

    fn give(&mut self, term: Term) {
        let term = terms::assumed(term);
        if !self.is_checked_for(&term) {
            add_type(&mut self.given, term);
        }
    }

    /// Whether the method checked the attribute for a type.
    fn is_checked_for(&self, term: &Term) -> bool {
        let own = terms::without_places(term);
        let mut types = self.checked_for.iter();
        types.any(|known| terms::without_places(known) == own)
    }
}

/// Adds one to the types that something may be of.
fn add_type(types: &mut Vec<Term>, term: Term) {
    let own = terms::without_places(&term);
    let is_known = |known: &Term| terms::without_places(known) == own;
    // One more than a type can hold says that they are too many.
    if types.len() <= MOST_TERM_NODES && !types.iter().any(is_known) {
        types.push(term);
    }
}

impl<'t> Reader<'t, '_> {
    /// An attribute that is given a value.
    pub(super) fn write_attribute(
        &mut self,
        node: Node<'t>,
        value: Option<Term>,
        annotation: Option<Term>,
        is_annotated: bool,
    ) {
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
            self.facts.word(name);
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
            self.hold(name, value, annotation, is_annotated, at);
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
        name: &'t str,
        value: Option<Term>,
        annotation: Option<Term>,
        is_annotated: bool,
        at: Span,
    ) {
        let is_checked = self
            .frames
            .last()
            .is_some_and(|frame| frame.checked.contains_key(name));
        let value = value.map(|value| {
            if is_checked {
                terms::without_variants(value, &|variant| self.is_given_before(variant))
            } else {
                value
            }
        });
        let frame = self.frames.last_mut();
        if let Some(types) = frame.and_then(|frame| frame.checked.get_mut(name)) {
            let term = value.clone().unwrap_or_else(|| terms::unknown(at));
            types.give(term);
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
        self.hold(name, Some(made), None, false, at);
        self.doubt(&terms::stated(TermKind::This, at), name);
    }

    /// Whether a variant of a type is one that [`Self::or_checked`] added for what the present method
    /// gave the attribute. A value that is given to it again would hold every one before it, and the
    /// type would grow with each.
    fn is_given_before(&self, variant: &Term) -> bool {
        let TermKind::Only { term, kept } = &variant.kind else {
            return false;
        };
        let TermKind::Member { receiver, name } = &term.kind else {
            return false;
        };
        // A check of a variable keeps a type that the text states.
        if receiver.kind != TermKind::This || kept.origin == Origin::Declared {
            return false;
        }
        let frame = self.frames.last();
        let types = frame.and_then(|frame| frame.checked.get(name.as_str()));
        types.is_some_and(|types| !types.is_checked_for(kept))
    }

    /// The types that the present method checked an attribute of its object for, and what it gave it
    /// since; none for any other expression. The first check that is reached begins them.
    pub(super) fn checked(&mut self, node: Node<'t>) -> Option<&mut CheckedTypes> {
        let object = node.child_by_field_name("object")?;
        let attribute = node.child_by_field_name("attribute")?;
        if !self.is_receiver(object) {
            return None;
        }
        let name = self.source.text(attribute);
        Some(self.frames.last_mut()?.checked.entry(name).or_default())
    }

    /// What an attribute of the own object is where it is read: what its class gives it, or one of
    /// the types that the method checked it for.
    pub(super) fn or_checked(&self, read: Term, name: &str, at: Span) -> Term {
        let types = self.frames.last().and_then(|frame| frame.checked.get(name));
        let types = types.into_iter();
        let types = types.flat_map(|types| types.checked_for.iter().chain(&types.given));
        let narrowed = types.map(|kept| {
            let (term, kept) = (Box::new(read.clone()), Box::new(kept.clone()));
            terms::stated(TermKind::Only { term, kept }, at)
        });
        let all = terms::union(std::iter::once(read.clone()).chain(narrowed), at);
        all.unwrap_or(read)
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
