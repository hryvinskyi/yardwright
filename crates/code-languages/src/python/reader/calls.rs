//! Calls, subscripts and members, with the names that are made while the program runs.

use tree_sitter::Node;
use yw_code_model::facts::{ModuleRef, NameGround, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::super::terms;
use super::super::written::{literal, only, parts, standard};
use super::Reader;
use super::annotations::joined;
use super::names::Meaning;
use super::values::Value;
use crate::parts::paths::NamePathBuilder;
use crate::parts::walk::Open;

/// The method by which an object is called.
const CALL: &str = "__call__";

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
        | TermKind::Place { .. }
        | TermKind::Awaited(_)
        | TermKind::Union(_)
        | TermKind::Without { .. }
        | TermKind::Only { .. }
        | TermKind::AsContract { .. } => terms::unknown(at),
    }
}

/// What a slice of a value gives: the same, but that a part of a tuple has any of its values at any of
/// its places.
fn sliced(term: Term, at: Span) -> Term {
    let is_tuple = matches!(
        &term.kind,
        TermKind::Named { path, .. } if path.candidates.is_empty() && path.written == "tuple"
    );
    if is_tuple {
        return terms::tuple_of_any(terms::element(&term, at), at);
    }
    if !terms::is_deferred(&term) {
        return term;
    }
    // Only the graph knows whether it is a tuple.
    let any = terms::tuple_of_any(terms::element(&term, at), at);
    terms::union([term, any], at).unwrap_or_else(|| terms::unknown(at))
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
        self.attribute_of(node, owner, role(left.field, above))
    }

    /// An attribute that is read of a value.
    pub(super) fn attribute_of(
        &mut self,
        node: Node<'_>,
        owner: Value,
        role: ReferenceRole,
    ) -> Value {
        let whole = self.source.span(node);
        let (Some(object), Some(attribute)) = (
            node.child_by_field_name("object"),
            node.child_by_field_name("attribute"),
        ) else {
            return Value::unknown(whole);
        };
        let name = self.source.text(attribute);
        let at = self.source.span(attribute);
        if let Some(module) = &owner.module
            && !self.is_patched(&owner.term, name)
        {
            return self.module_member(node, module, name, at, role);
        }
        let mut value = self.member_of(owner.term, name, at, role);
        if self.is_receiver(object) {
            value.term = self.or_checked(value.term, name, at);
        }
        value
    }

    /// A member by its name. What this file gives another value leads nowhere.
    fn member_of(&mut self, owner: Term, name: &str, at: Span, role: ReferenceRole) -> Value {
        let receiver = if self.is_patched(&owner, name) {
            Term::unknown(GapReason::DynamicRegistration, Some(at))
        } else {
            owner
        };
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
        node: Node<'_>,
        module: &ModuleRef,
        name: &str,
        at: Span,
        role: ReferenceRole,
    ) -> Value {
        let written = self.source.text(node);
        let path = NamePathBuilder::new(written)
            .candidate(NameGround::Import, 0, module.clone(), name, &[])
            .build();
        let inside = joined(module, name).filter(|inside| self.is_submodule(inside));
        if inside.is_none() {
            self.refer(role, name, Target::Path(path.clone()), at);
        }
        Value {
            called: Some(terms::result_of(path.clone(), at)),
            module: inside,
            ..Value::of(terms::value_of(path, at))
        }
    }

    /// Whether the file imports a module by its whole name, so that the name in the module around it is
    /// known to be a module.
    pub(super) fn is_submodule(&self, module: &ModuleRef) -> bool {
        match module {
            ModuleRef::Absolute(segments) => self.outline.submodules.contains(&segments.join(".")),
            ModuleRef::Tree(_)
            | ModuleRef::Root(_)
            | ModuleRef::Named(_)
            | ModuleRef::Package { .. } => false,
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
            return Value::of(self.call_of_named(node, named, &function, at));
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
            "isinstance" => {
                // Wherever it stands, it says of an attribute what that may be.
                self.checks(node);
                terms::builtin("bool", at)
            }
            "issubclass" | "hasattr" | "callable" => terms::builtin("bool", at),
            "len" => terms::builtin("int", at),
            "list" | "set" | "tuple" | "dict" => terms::nameless(name, Vec::new(), at),
            _ => terms::unknown(at),
        };
        Value::of(term)
    }

    /// What calling something that the language does not bring gives. `cast` gives what it is told.
    pub(super) fn call_of_named(
        &mut self,
        call: Node<'_>,
        named: Node<'_>,
        function: &Value,
        at: Span,
    ) -> Term {
        let is_cast = self
            .library(named)
            .is_some_and(|(module, name)| standard(&module) == "typing" && name == "cast");
        let written = call.child_by_field_name("arguments").map(parts);
        match written.as_deref() {
            Some([stated, _]) if is_cast => terms::assumed_throughout(self.type_as_value(*stated)),
            _ => self.call_of_object(call, named, function, at),
        }
    }

    /// What calling a value gives. An object is called by its method `__call__`, whose name the text
    /// does not write: that use stands at the bracket that opens the call, as every name of what is
    /// called has a use of its own at its place.
    pub(super) fn call_of_object(
        &mut self,
        call: Node<'_>,
        named: Node<'_>,
        function: &Value,
        at: Span,
    ) -> Term {
        let bracket = call.child_by_field_name("arguments");
        let Some(bracket) = bracket.filter(|_| self.is_object(named, function)) else {
            return called(function, at);
        };
        self.runs_object(function, bracket.start_byte());
        if function.called.is_some() || terms::is_unknown(&function.term) {
            return called(function, at);
        }
        terms::result_of_member(function.term.clone(), CALL, at)
    }

    /// A decorator is called with what stands under it, and one that is an object by its `__call__`.
    /// No bracket opens that call, so the use stands at the sign before the decorator.
    pub(super) fn decorates(&mut self, left: &Open<'t, Value>) {
        let Some(written) = only(left.node) else {
            return;
        };
        let is_builtin = written.kind() == "identifier"
            && matches!(
                self.meaning(self.source.text(written), written.start_byte()),
                Meaning::Builtin
            );
        // What the language and its library bring to decorate with is no object of the program.
        if is_builtin || self.keeps_what_it_decorates(written) {
            return;
        }
        let given = left.parts.iter().find(|part| part.node == written);
        if let Some(function) = given.map(|part| part.gives.clone())
            && self.is_object(written, &function)
        {
            self.runs_object(&function, left.node.start_byte());
        }
    }

    /// States that `__call__` of an object runs, at one byte of the text.
    fn runs_object(&mut self, object: &Value, start: usize) {
        let target = Target::Member {
            receiver: object.term.clone(),
            name: CALL.to_owned(),
        };
        let mark = self.source.between(start, start.saturating_add(1));
        self.refer(ReferenceRole::Call, CALL, target, mark);
    }

    /// Whether what is called is an object, as far as nothing says that it is a function or a class,
    /// whose own name has the use then.
    fn is_object(&self, named: Node<'_>, function: &Value) -> bool {
        let is_name = named.kind() == "identifier";
        let is_variable =
            is_name && self.is_module_variable(self.source.text(named), named.start_byte());
        is_variable
            || function.called.is_none()
                && match &function.term.kind {
                    TermKind::Unknown(_)
                    | TermKind::Parameter { .. }
                    | TermKind::This
                    | TermKind::ResultOf(_)
                    | TermKind::ValueOf(_)
                    | TermKind::Element(_)
                    | TermKind::Place { .. }
                    | TermKind::Awaited(_)
                    | TermKind::Union(_)
                    | TermKind::Without { .. }
                    | TermKind::Only { .. }
                    | TermKind::AsContract { .. } => true,
                    TermKind::Named { path, .. } => !path.candidates.is_empty(),
                    // The use of the member tells which method is called, unless it is a field.
                    TermKind::Member { receiver, name } => {
                        is_name || receiver.kind == TermKind::This && self.is_own_field(name)
                    }
                    TermKind::Null
                    | TermKind::Builtin(_)
                    | TermKind::Parent
                    | TermKind::Class(_)
                    | TermKind::Function { .. } => false,
                }
    }

    /// Whether the present class gives a name a value and no method.
    fn is_own_field(&self, name: &str) -> bool {
        let class = self.classes.last();
        class.is_some_and(|class| class.fields.contains_key(name))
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
        let mut value = self.member_of(owner.term.clone(), name, span, role);
        if written.first().is_some_and(|own| self.is_receiver(*own)) {
            value.term = self.or_checked(value.term, name, span);
        }
        value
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
        let frame = self.frames.last();
        if matches!(owner.term.kind, TermKind::This)
            && frame.is_some_and(|frame| frame.receiver.is_some())
        {
            let value = given.get(2).map(|value| value.term.clone());
            let value = (!is_removal).then(|| value.unwrap_or_else(|| terms::unknown(span)));
            self.hold(name, value, None, false, span);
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
            return Value::of(sliced(owner.term, at));
        }
        let number = index
            .filter(|index| index.kind() == "integer")
            .and_then(|index| self.source.text(index).parse::<usize>().ok());
        if let Some(item) = number.and_then(|number| owner.items.get(number)) {
            return item.clone();
        }
        let key = terms::Key::written(index.map(|index| self.source.text(index)));
        Value::of(terms::item(&owner.term, key, at))
    }
}
