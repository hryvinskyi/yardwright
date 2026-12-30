//! Calls, subscripts and members, with the names that are made while the program runs.

use tree_sitter::Node;
use yw_code_model::facts::{ModuleRef, NameGround, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::super::terms;
use super::super::written::{literal, parts, standard};
use super::Reader;
use super::annotations::{Depth, joined};
use super::names::Meaning;
use super::values::Value;
use crate::parts::paths::NamePathBuilder;
use crate::parts::walk::Open;

/// The role of what stands here: a call where it is what is called, or decorates.
fn role(field: Option<&str>, above: Option<&Open<'_, Value>>) -> ReferenceRole {
    let around = above.map_or("", |above| above.node.kind());
    if around == "decorator" || around == "call" && field == Some("function") {
        ReferenceRole::Call
    } else {
        ReferenceRole::Value
    }
}

/// What calling a value gives.
fn called(function: &Value, at: Span) -> Term {
    if let Some(called) = &function.called {
        return called.clone();
    }
    match &function.term.kind {
        TermKind::Function { result } => (**result).clone(),
        TermKind::Member { receiver, name } => {
            terms::result_of_member((**receiver).clone(), name, at)
        }
        TermKind::Class(of) => (**of).clone(),
        TermKind::Unknown(_)
        | TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Named { .. }
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::ResultOf(_)
        | TermKind::ValueOf(_)
        | TermKind::Element(_)
        | TermKind::Awaited(_)
        | TermKind::Union(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. } => terms::unknown(at),
    }
}

impl<'t> Reader<'t, '_> {
    pub(super) fn identifier(
        &mut self,
        node: Node<'t>,
        field: Option<&str>,
        above: Option<&Open<'t, Value>>,
    ) -> Value {
        let at = self.source.span(node);
        if self.targets.contains(&node.id()) {
            return Value::unknown(at);
        }
        let name = self.source.text(node);
        self.read_name(name, at, node.start_byte(), role(field, above))
    }

    pub(super) fn attribute(
        &mut self,
        left: Open<'t, Value>,
        above: Option<&Open<'t, Value>>,
    ) -> Value {
        let node = left.node;
        let whole = self.source.span(node);
        let owner = left.gave("object").cloned();
        let owner = owner.unwrap_or_else(|| Value::unknown(whole));
        if self.targets.contains(&node.id()) {
            self.owners.insert(node.id(), owner);
            return Value::unknown(whole);
        }
        let (Some(object), Some(attribute)) = (
            node.child_by_field_name("object"),
            node.child_by_field_name("attribute"),
        ) else {
            return Value::unknown(whole);
        };
        let name = self.source.text(attribute);
        let at = self.source.span(attribute);
        let role = role(left.field, above);
        if self.is_patched(&owner.term, name) {
            let receiver = Term::unknown(GapReason::DynamicRegistration, Some(at));
            return self.member_of(receiver, name, at, role);
        }
        if let Some(module) = &owner.module {
            return self.module_member(node, module, name, at, role);
        }
        // What a check left of an attribute of the own object is its type from there on.
        let narrowed = self
            .scopes
            .get(self.source.text(node))
            .filter(|_| self.is_receiver(object))
            .cloned();
        let mut value = self.member_of(owner.term, name, at, role);
        if let Some(narrowed) = narrowed {
            value.term = narrowed;
        }
        value
    }

    fn member_of(&mut self, receiver: Term, name: &str, at: Span, role: ReferenceRole) -> Value {
        let target = Target::Member {
            receiver: receiver.clone(),
            name: name.to_owned(),
        };
        self.refer(role, name, target, at);
        Value::of(terms::member(receiver, name, at))
    }

    /// A name of what `import` brought: a module inside it that was imported too, or a name that it
    /// declares.
    fn module_member(
        &mut self,
        node: Node<'t>,
        module: &ModuleRef,
        name: &str,
        at: Span,
        role: ReferenceRole,
    ) -> Value {
        let written = self.source.text(node);
        let path = NamePathBuilder::new(written)
            .candidate(NameGround::Import, 0, module.clone(), name, &[])
            .build();
        let inside = joined(module, name).filter(|inside| match inside {
            ModuleRef::Absolute(segments) => self.outline.submodules.contains(&segments.join(".")),
            ModuleRef::Tree(_)
            | ModuleRef::Root(_)
            | ModuleRef::Named(_)
            | ModuleRef::Package { .. } => false,
        });
        if inside.is_none() {
            self.refer(role, name, Target::Path(path.clone()), at);
        }
        Value {
            called: Some(terms::result_of(path.clone(), at)),
            module: inside,
            ..Value::of(terms::value_of(path, at))
        }
    }

    pub(super) fn call(&mut self, left: Open<'t, Value>, above: Option<&Open<'t, Value>>) -> Value {
        let node = left.node;
        let at = self.source.span(node);
        let function = left.gave("function").cloned();
        let function = function.unwrap_or_else(|| Value::unknown(at));
        let given = left
            .gave("arguments")
            .map(|arguments| arguments.items.clone());
        let given = given.unwrap_or_default();
        let Some(named) = node.child_by_field_name("function") else {
            return Value::unknown(at);
        };
        let written = node
            .child_by_field_name("arguments")
            .map(parts)
            .unwrap_or_default();
        let name = self.source.text(named);
        let is_builtin = named.kind() == "identifier"
            && matches!(self.meaning(name, named.start_byte()), Meaning::Builtin);
        if !is_builtin {
            let is_cast = self
                .library(named)
                .is_some_and(|(module, name)| standard(&module) == "typing" && name == "cast");
            let stated = written.first().filter(|_| is_cast && written.len() == 2);
            let term = match stated {
                Some(stated) => terms::assumed(self.annotation(*stated, Depth::UNTOLD)),
                None => called(&function, at),
            };
            return Value::of(term);
        }
        let term = match name {
            "getattr" => {
                let role = role(left.field, above);
                return self.member_by_text(&written, &given, at, role);
            }
            "setattr" | "delattr" => {
                self.set_by_text(&written, &given, at, name == "delattr");
                terms::null(at)
            }
            "eval" | "exec" => {
                self.gap(GapReason::DynamicName, at);
                terms::unknown(at)
            }
            "globals" | "locals" | "vars" => {
                return Value {
                    is_namespace: true,
                    ..Value::unknown(at)
                };
            }
            "super" => terms::stated(TermKind::Parent, at),
            "str" | "int" | "float" | "bool" | "bytes" => terms::builtin(name, at),
            "isinstance" | "issubclass" | "hasattr" | "callable" => terms::builtin("bool", at),
            "len" => terms::builtin("int", at),
            "list" | "set" | "tuple" | "dict" => terms::nameless(name, Vec::new(), at),
            _ => terms::unknown(at),
        };
        Value::of(term)
    }

    /// `getattr(owner, "name")` is a use of the member; with any other second argument it may be
    /// a use of any one.
    fn member_by_text(
        &mut self,
        written: &[Node<'t>],
        given: &[Value],
        at: Span,
        role: ReferenceRole,
    ) -> Value {
        let text = written.get(1).and_then(|name| literal(*name, self.source));
        let (Some((name, content)), Some(owner)) = (text, given.first()) else {
            self.gap(GapReason::DynamicName, at);
            return Value::unknown(at);
        };
        let span = self.source.span(content);
        self.member_of(owner.term.clone(), name, span, role)
    }

    /// `setattr` and `delattr` with a name that the text gives write the member as an assignment
    /// and a `del` do.
    fn set_by_text(&mut self, written: &[Node<'t>], given: &[Value], at: Span, is_removal: bool) {
        let text = written.get(1).and_then(|name| literal(*name, self.source));
        let (Some((name, content)), Some(owner)) = (text, given.first()) else {
            self.gap(GapReason::DynamicName, at);
            return;
        };
        let span = self.source.span(content);
        if self.is_patched(&owner.term, name) {
            self.gap(GapReason::DynamicRegistration, at);
            return;
        }
        if let Some(object) = written.first() {
            self.doubt_written(*object, &owner.term, name);
        }
        let receiver = self.frames.last().and_then(|frame| frame.receiver);
        if matches!(owner.term.kind, TermKind::This)
            && let Some(receiver) = receiver
        {
            let value = given.get(2).map(|value| value.term.clone());
            let value = (!is_removal).then(|| value.unwrap_or_else(|| terms::unknown(span)));
            let place = format!("{receiver}.{name}");
            self.hold(&place, name, value, None, false, span);
        }
        let target = Target::Member {
            receiver: owner.term.clone(),
            name: name.to_owned(),
        };
        self.refer(ReferenceRole::Field, name, target, span);
    }

    pub(super) fn subscript(&mut self, left: Open<'t, Value>) -> Value {
        let node = left.node;
        let at = self.source.span(node);
        let owner = left.gave("value").cloned();
        let owner = owner.unwrap_or_else(|| Value::unknown(at));
        if owner.is_namespace {
            self.gap(GapReason::DynamicName, at);
            return Value::unknown(at);
        }
        let mut cursor = node.walk();
        let indexes: Vec<Node<'t>> = node
            .children_by_field_name("subscript", &mut cursor)
            .collect();
        let index = match indexes.as_slice() {
            [index] => Some(*index),
            _ => None,
        };
        if index.is_some_and(|index| index.kind() == "slice") {
            return Value::of(owner.term);
        }
        let number = index
            .filter(|index| index.kind() == "integer")
            .and_then(|index| self.source.text(index).parse::<usize>().ok());
        if let Some(item) = number.and_then(|number| owner.items.get(number)) {
            return item.clone();
        }
        Value::of(terms::item(&owner.term, number.is_some(), at))
    }
}
