//! Calls, and members that are taken without calling them.

use tree_sitter::Node;
use yw_code_model::facts::{NamePath, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::values::Value;
use super::{Gives, Reader, taken, taken_value, terms};
use crate::parts::checks::Checks;
use crate::parts::walk::Open;
use crate::php::names::{NameKind, Written};
use crate::php::written::{
    is_identifier, is_not_called, last_name, reaches_all_variables, variable,
};

/// The arguments of a call, each with its node.
type Arguments<'t> = Vec<(Node<'t>, Value<'t>)>;

impl<'t> Reader<'t, '_> {
    pub(super) fn arguments(
        &mut self,
        left: &mut Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Gives<'t> {
        // Nobody asks what is given to a method.
        if above.is_none_or(|above| above.node.kind() != "function_call_expression") {
            return Gives::Arguments(Vec::new());
        }
        let given = left.parts.drain(..);
        let values = given.filter_map(|part| Some((part.node, part.gives.into_value()?)));
        Gives::Arguments(values.collect())
    }

    /// The type before `::`, whose members are its own.
    pub(super) fn scope(&self, left: &mut Open<'t, Gives<'t>>) -> Term {
        let at = self.source.span(left.node);
        match taken(left, "scope") {
            Some(Gives::Type(term)) => term,
            // A text there names the class, and which one is not told.
            Some(Gives::Value(value)) if !matches!(value.term.kind, TermKind::Builtin(_)) => {
                value.term
            }
            _ => terms::unknown(at),
        }
    }

    pub(super) fn member(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let of = taken_value(left, "object", self.source);
        let name = left.node.child_by_field_name("name");
        let term = name.map_or_else(|| terms::unknown(at), |name| self.field(name, of.term, at));
        Value {
            root: of.root,
            ..Value::of(term, at)
        }
    }

    /// A field of a value or a class, stated and as a type.
    fn field(&mut self, name: Node<'t>, of: Term, at: Span) -> Term {
        let Some((name, place)) = self.member_name(name) else {
            self.made_name(self.source.span(name));
            return terms::unknown(at);
        };
        let target = Target::Member {
            receiver: of.clone(),
            name: name.to_owned(),
        };
        self.refer(ReferenceRole::Field, name, target, place);
        terms::member(of, name, at)
    }

    pub(super) fn static_property(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let of = self.scope(left);
        let written = left.node.child_by_field_name("name");
        let inner = written
            .filter(|own| variable(*own, self.source).is_some())
            .and_then(|own| own.named_child(0));
        let term = match (inner, written) {
            (Some(name), _) => self.field(name, of, at),
            (None, Some(name)) => {
                self.made_name(self.source.span(name));
                terms::unknown(at)
            }
            (None, None) => terms::unknown(at),
        };
        Value::of(term, at)
    }

    /// `X::NAME`, and `X::class`, which is the name of the class.
    pub(super) fn class_constant(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let of = left.parts.drain(..).next().map(|part| part.gives);
        let class = match of {
            Some(Gives::Type(term)) => term,
            Some(Gives::Value(value)) => value.term,
            _ => terms::unknown(at),
        };
        let Some(name) = node.child(node.child_count().saturating_sub(1)) else {
            return Value::unknown(at);
        };
        if self.source.text(name).eq_ignore_ascii_case("class") {
            return Value {
                class: Some(class),
                is_fixed: true,
                ..Value::of(terms::builtin("string", at), at)
            };
        }
        // `X::{$name}` ends with the bracket.
        let name = if name.is_named() {
            name
        } else {
            node.named_child(1).unwrap_or(name)
        };
        Value {
            is_fixed: true,
            ..Value::of(self.field(name, class, at), at)
        }
    }

    /// `new X`, or `new` with a class that the text writes out or that the program finds.
    pub(super) fn creation(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let mut term = None;
        for part in left.parts.drain(..) {
            match part.gives {
                Gives::Type(own) => term = Some(own),
                Gives::Value(value) => {
                    self.made_name(value.at);
                }
                Gives::Arguments(_) | Gives::Element(..) => {}
            }
        }
        Value::of(term.unwrap_or_else(|| terms::unknown(at)), at)
    }

    pub(super) fn method_call(&mut self, left: &mut Open<'t, Gives<'t>>, of: Term) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let Some(written) = node.child_by_field_name("name") else {
            return Value::unknown(at);
        };
        let is_named = node
            .child_by_field_name("arguments")
            .is_some_and(is_not_called);
        let Some((name, place)) = self.member_name(written) else {
            self.made_name(self.source.span(written));
            return Value::unknown(at);
        };
        let role = role_of_call(is_named);
        let target = Target::Member {
            receiver: of.clone(),
            name: name.to_owned(),
        };
        self.refer(role, name, target, place);
        called(terms::result_of_member(of, name, at), is_named, at)
    }

    pub(super) fn call(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let arguments = match taken(left, "arguments") {
            Some(Gives::Arguments(arguments)) => arguments,
            _ => Vec::new(),
        };
        self.settle_defined(node, arguments.get(1).map(|(_, value)| &value.term));
        let Some(function) = node.child_by_field_name("function") else {
            return Value::unknown(at);
        };
        let is_named = node
            .child_by_field_name("arguments")
            .is_some_and(is_not_called);
        if !matches!(function.kind(), "name" | "qualified_name" | "relative_name") {
            let of = taken_value(left, "function", self.source);
            return self.call_of_value(of, is_named, at);
        }
        if let Some(value) = self.of_language(function, &arguments, at) {
            return value;
        }
        let role = role_of_call(is_named);
        let path = self.refer_to(function, NameKind::Function, role);
        if !is_named {
            self.call_by_argument(function, &arguments);
        }
        let value = called(terms::result_of(path, at), is_named, at);
        Value {
            is_fixed: self.is_directory_of_fixed(function, &arguments),
            checks: self.checks_of_call(function, &arguments, at),
            ..value
        }
    }

    /// Calls a value: a function that is at hand, or an object that is made to be called.
    fn call_of_value(&mut self, of: Value<'t>, is_named: bool, at: Span) -> Value<'t> {
        const INVOKED: &str = "__invoke";
        if let TermKind::Function { result } = of.term.kind {
            return called(*result, is_named, at);
        }
        if !matches!(&of.term.kind, TermKind::Named { path, .. } if is_object(path)) {
            self.made_name(of.at);
            return Value::unknown(at);
        }
        let role = role_of_call(is_named);
        let target = Target::Member {
            receiver: of.term.clone(),
            name: INVOKED.to_owned(),
        };
        self.refer(role, INVOKED, target, of.at);
        called(terms::result_of_member(of.term, INVOKED, at), is_named, at)
    }

    /// What is written as a call of a function and belongs to the language itself.
    fn of_language(
        &mut self,
        function: Node<'t>,
        arguments: &Arguments<'t>,
        at: Span,
    ) -> Option<Value<'t>> {
        let first = arguments.first().map(|(_, value)| value);
        let truth = |checks| Value {
            checks,
            ..Value::of(terms::builtin("bool", at), at)
        };
        match self.source.text(function).to_ascii_lowercase().as_str() {
            "isset" => {
                let mut all = arguments.iter().map(|(_, value)| {
                    let checks = Checks::is(value.place, terms::null(at), at).turned();
                    if value.place.is_some() {
                        checks
                    } else {
                        // What is a part of nothing is not there.
                        Checks::is_set(value.root, at)
                    }
                });
                let first = all.next().unwrap_or_default();
                Some(truth(all.fold(first, Checks::and)))
            }
            "empty" => {
                let checks = first.map(|value| self.checks(value.clone()).turned());
                Some(truth(checks.unwrap_or_default()))
            }
            "exit" | "die" => {
                self.scopes.leave();
                Some(Value {
                    is_never: true,
                    ..Value::unknown(at)
                })
            }
            "eval" => {
                self.gap(GapReason::DynamicRegistration, at, None);
                self.lose_all();
                Some(Value::unknown(at))
            }
            _ => None,
        }
    }

    /// The functions that call, or change, what they are given.
    fn call_by_argument(&mut self, function: Node<'t>, arguments: &Arguments<'t>) {
        let name = self.plain_name(function);
        if reaches_all_variables(&name) {
            self.lose_all();
        }
        let first = arguments.first();
        match name.as_str() {
            "call_user_func" | "call_user_func_array" => {
                if let Some((node, value)) = first {
                    self.call_later(*node, value);
                }
            }
            "assert" => {
                if let Some((_, value)) = first {
                    let checks = self.checks(value.clone());
                    self.apply(checks.assumed());
                }
            }
            _ => {}
        }
    }

    /// States what a function is given to call.
    fn call_later(&mut self, node: Node<'t>, value: &Value<'t>) {
        if let Some((receiver, name)) = &value.method {
            self.refer_to_method(receiver.clone(), name.text, name.start);
        } else if value.is_callable || matches!(value.term.kind, TermKind::Function { .. }) {
            // The text of it was read where it stands.
        } else if let Some(text) = value.text.filter(|text| {
            text.text
                .split('\\')
                .all(|part| part.is_empty() || is_identifier(part))
        }) {
            let written = Written::from_top(text.text);
            let path = self.leads(&written, NameKind::Function);
            let end = text.start + text.text.len();
            let at = self.source.between(end - written.name().len(), end);
            self.refer(ReferenceRole::Value, written.name(), Target::Path(path), at);
        } else {
            self.made_name(self.source.span(node));
        }
    }

    fn checks_of_call(
        &self,
        function: Node<'t>,
        arguments: &Arguments<'t>,
        at: Span,
    ) -> Checks<'t> {
        let first = arguments.first().map(|(_, value)| value);
        match (self.plain_name(function).as_str(), first) {
            ("is_null", Some(value)) => Checks::is(value.place, terms::null(at), at),
            _ => Checks::default(),
        }
    }

    /// Whether a call only takes a directory from a path that is written out.
    fn is_directory_of_fixed(&self, function: Node<'t>, arguments: &Arguments<'t>) -> bool {
        self.plain_name(function) == "dirname" && arguments.iter().all(|(_, value)| value.is_fixed)
    }

    /// The name of a function of the language, in the case that it is told by.
    fn plain_name(&self, function: Node<'t>) -> String {
        self.source.text(last_name(function)).to_ascii_lowercase()
    }
}

const fn role_of_call(is_named: bool) -> ReferenceRole {
    if is_named {
        ReferenceRole::Value
    } else {
        ReferenceRole::Call
    }
}

/// What a call gives, or the function itself when it is only named.
fn called<'t>(result: Term, is_named: bool, at: Span) -> Value<'t> {
    if is_named {
        let term = terms::function(result, at, Origin::Declared);
        return Value {
            is_callable: true,
            ..Value::of(term, at)
        };
    }
    Value::of(result, at)
}

/// Whether a type is that of an object whose class says what calling it does. A closure is made
/// somewhere else.
fn is_object(path: &NamePath) -> bool {
    !path.candidates.is_empty() && !path.name().eq_ignore_ascii_case("closure")
}
