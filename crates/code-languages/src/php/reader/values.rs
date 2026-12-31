//! What an expression gives.

use tree_sitter::Node;
use yw_code_model::facts::{ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::types::of_language;
use super::{Gives, Reader, first_value, taken, taken_value, terms};
use crate::parts::checks::Checks;
use crate::parts::walk::Open;
use crate::php::names::{NameKind, Written};
use crate::php::written::{Literal, is_identifier, literal, segments};

/// What is known of a value.
#[derive(Debug, Clone)]
pub(in crate::php) struct Value<'t> {
    pub(super) term: Term,
    pub(super) at: Span,
    /// The variable that it is read from.
    pub(super) place: Option<&'t str>,
    /// The variable that it is a part of, however deep.
    pub(super) root: Option<&'t str>,
    pub(super) checks: Checks<'t>,
    /// Whether it is written out as `null`, `true` or `false`.
    pub(super) is_written: bool,
    /// Whether it is the same in every run.
    pub(super) is_fixed: bool,
    /// Whether the program does not go on behind it.
    pub(super) is_never: bool,
    pub(super) text: Option<Literal<'t>>,
    /// The class whose name it is.
    pub(super) class: Option<Term>,
    /// Whether the text tells what calling it runs.
    pub(super) is_callable: bool,
    /// The method that it names when it is taken for something to call.
    pub(super) method: Option<(Term, Literal<'t>)>,
}

impl<'t> Value<'t> {
    pub(super) fn of(term: Term, at: Span) -> Self {
        Self {
            term,
            at,
            place: None,
            root: None,
            checks: Checks::default(),
            is_written: false,
            is_fixed: false,
            is_never: false,
            text: None,
            class: None,
            is_callable: false,
            method: None,
        }
    }

    pub(super) fn unknown(at: Span) -> Self {
        Self::of(terms::unknown(at), at)
    }

    fn never(at: Span) -> Self {
        Self {
            is_never: true,
            ..Self::unknown(at)
        }
    }

    fn fixed(term: Term, at: Span) -> Self {
        Self {
            is_fixed: true,
            ..Self::of(term, at)
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// What an expression gives, once its parts are known.
    pub(super) fn value(
        &mut self,
        left: &mut Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Option<Gives<'t>> {
        let node = left.node;
        let at = self.source.span(node);
        let value = match node.kind() {
            "parenthesized_expression" | "error_suppression_expression" => Value {
                at,
                ..first_value(left, self.source)
            },
            "argument" => {
                if let Some(name) = node.child_by_field_name("name") {
                    self.facts.word(self.source.text(name));
                }
                let last = left.parts.pop().map(|part| part.gives);
                last.and_then(Gives::into_value)
                    .unwrap_or_else(|| Value::unknown(at))
            }
            "arguments" => return Some(self.arguments(left, above)),
            "string" | "encapsed_string" => self.text(node),
            "heredoc" | "nowdoc" => Value::of(terms::builtin("string", at), at),
            "integer" => Value::fixed(terms::builtin("int", at), at),
            "float" => Value::fixed(terms::builtin("float", at), at),
            "boolean" | "null" => {
                let term = of_language(self.source.text(node), at);
                Value {
                    is_written: true,
                    ..Value::fixed(term.unwrap_or_else(|| terms::unknown(at)), at)
                }
            }
            "array_element_initializer" => return Some(self.array_element(left)),
            "array_creation_expression" => self.array(left),
            "subscript_expression" => {
                let of = first_value(left, self.source);
                Value {
                    root: of.root,
                    ..Value::of(terms::element(&of.term, at), at)
                }
            }
            "member_access_expression" | "nullsafe_member_access_expression" => self.member(left),
            "scoped_property_access_expression" => self.static_property(left),
            "class_constant_access_expression" => self.class_constant(left),
            "function_call_expression" => self.call(left),
            "member_call_expression" | "nullsafe_member_call_expression" => {
                let of = taken_value(left, "object", self.source);
                Value {
                    root: of.root,
                    ..self.method_call(left, of.term)
                }
            }
            "scoped_call_expression" => {
                let of = self.scope(left);
                self.method_call(left, of)
            }
            "object_creation_expression" => self.creation(left),
            "clone_expression" => {
                let term = first_value(left, self.source).term;
                Value::of(term, at)
            }
            "cast_expression" => self.cast(node, at),
            "conditional_expression" => self.either(left),
            "match_condition_list" => self.alternatives(left),
            "match_conditional_expression" | "match_default_expression" => {
                taken_value(left, "return_expression", self.source)
            }
            "match_block" => self.arms(left),
            "match_expression" => taken_value(left, "body", self.source),
            "unary_op_expression" => {
                let of = taken_value(left, "argument", self.source);
                if self.operator(node) == "!" {
                    Value {
                        checks: self.checks(of).turned(),
                        ..Value::of(terms::builtin("bool", at), at)
                    }
                } else {
                    Value::unknown(at)
                }
            }
            "binary_expression" => self.binary(left),
            "throw_expression" => {
                self.scopes.leave();
                Value::never(at)
            }
            "yield_expression" => {
                if let Some(own) = self.functions.last_mut() {
                    own.is_generator = true;
                }
                Value::unknown(at)
            }
            "print_intrinsic" | "dynamic_variable_name" => Value::unknown(at),
            _ => return None,
        };
        Gives::value(value)
    }

    /// A text. One that names a method of a class is a use of it.
    fn text(&mut self, node: Node<'t>) -> Value<'t> {
        let at = self.source.span(node);
        let text = literal(node, self.source);
        let is_method = text.is_some_and(|text| self.refer_to_method_in(text));
        Value {
            text,
            is_callable: is_method,
            ..Value::fixed(terms::builtin("string", at), at)
        }
    }

    /// States the class and the method that a text such as `Acme\Post::send` names.
    fn refer_to_method_in(&mut self, text: Literal<'t>) -> bool {
        let Some((class, method)) = text.text.split_once("::") else {
            return false;
        };
        let names = segments(class);
        let Some(last) = names
            .last()
            .filter(|_| names.iter().all(|own| is_identifier(own)))
        else {
            return false;
        };
        if !is_identifier(method) {
            return false;
        }
        let end = text.start + class.len();
        let at = self.source.between(end - last.len(), end);
        let path = self.leads(&Written::from_top(class), NameKind::Class);
        self.refer(ReferenceRole::Value, last, Target::Path(path.clone()), at);
        let receiver = terms::class(terms::named(path, Vec::new(), at));
        self.refer_to_method(receiver, method, end + 2);
        true
    }

    /// States that a method is named as a value.
    pub(super) fn refer_to_method(&mut self, receiver: Term, name: &str, start: usize) {
        let at = self.source.between(start, start + name.len());
        let target = Target::Member {
            receiver,
            name: name.to_owned(),
        };
        self.refer(ReferenceRole::Value, name, target, at);
    }

    fn array_element(&mut self, left: &mut Open<'t, Gives<'t>>) -> Gives<'t> {
        let node = left.node;
        let has_key = node.child(1).is_some_and(|child| child.kind() == "=>");
        let last = u32::try_from(node.named_child_count()).unwrap_or(1);
        let own = node.named_child(last.saturating_sub(1));
        let given = left.parts.pop().filter(|part| Some(part.node) == own);
        let at = self.source.span(own.unwrap_or(node));
        let value = given
            .and_then(|part| part.gives.into_value())
            .unwrap_or_else(|| Value::unknown(at));
        Gives::Element(Box::new(value), has_key)
    }

    fn array(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let mut has_keys = false;
        let mut own = Vec::new();
        for part in left.parts.drain(..) {
            match part.gives {
                Gives::Element(value, has_key) => {
                    has_keys |= has_key;
                    own.push(*value);
                }
                // Values that are taken over out of another array.
                Gives::Value(value) => {
                    own.push(Value::of(terms::element(&value.term, value.at), value.at))
                }
                Gives::Type(_) | Gives::Arguments(_) => {}
            }
        }
        let method = if has_keys { None } else { method_in(&own) };
        let is_method = method.as_ref().is_some_and(|(_, _, is_surely)| *is_surely);
        let mut left_over = None;
        if let Some((receiver, name, is_surely)) = method {
            if is_surely {
                self.refer_to_method(receiver, name.text, name.start);
            } else {
                // It may be a method all the same.
                self.facts.word(name.text);
                left_over = Some((receiver, name));
            }
        }
        let held = terms::union(own.into_iter().map(|value| value.term), at);
        let term = terms::nameless("array", held.into_iter().collect(), at);
        Value {
            is_callable: is_method,
            method: left_over,
            ..Value::of(term, at)
        }
    }

    fn cast(&self, node: Node<'t>, at: Span) -> Value<'t> {
        let written = node.child_by_field_name("type");
        let written = written.map_or("", |own| self.source.text(own));
        let name = match written.to_ascii_lowercase().as_str() {
            "int" | "integer" => "int",
            "float" | "double" | "real" => "float",
            "bool" | "boolean" => "bool",
            "string" | "binary" => "string",
            "array" => "array",
            _ => return Value::unknown(at),
        };
        Value::of(terms::builtin(name, at), at)
    }

    /// `a ? b : c` and `a ?: c`.
    fn either(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let condition = taken_value(left, "condition", self.source);
        let has_body = left.node.child_by_field_name("body").is_some();
        let body = taken_value(left, "body", self.source);
        let other = taken_value(left, "alternative", self.source);
        if has_body {
            return one_of([body, other], at);
        }
        let term = terms::without(condition.term.clone(), terms::falsy(at), at);
        let checks = self.checks(condition);
        self.scopes.branch();
        self.apply(checks.when_true);
        one_of([Value::of(term, at), other], at)
    }

    /// The conditions of one arm of a `match`, of which any will do. They say something by being
    /// what the `match` compares them with.
    fn alternatives(&self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let Some(is_true) = self.matched.last().copied().flatten() else {
            return Value::unknown(at);
        };
        let mut all = left
            .parts
            .drain(..)
            .filter_map(|part| part.gives.into_value())
            .map(|value| {
                let checks = self.checks(value);
                if is_true { checks.turned() } else { checks }
            });
        let first = all.next().unwrap_or_default();
        Value {
            checks: all.fold(first, Checks::and).turned(),
            ..Value::unknown(at)
        }
    }

    fn arms(&self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let arms = left.parts.drain(..);
        one_of(arms.filter_map(|part| part.gives.into_value()), at)
    }

    /// The value behind `.=`, `??=` and the like.
    pub(super) fn augmented(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let at = self.source.span(left.node);
        let operator = self.operator(left.node);
        let before = taken_value(left, "left", self.source);
        let right = taken_value(left, "right", self.source);
        match operator {
            "??=" => {
                let before = terms::without(before.term, terms::null(at), at);
                one_of([Value::of(before, at), right], at)
            }
            ".=" => Value::of(terms::builtin("string", at), at),
            _ => Value::unknown(at),
        }
    }

    fn binary(&mut self, left: &mut Open<'t, Gives<'t>>) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let operator = self.operator(node).to_ascii_lowercase();
        let one = taken_value(left, "left", self.source);
        if operator == "instanceof" {
            let class = taken(left, "right").and_then(Gives::into_type);
            let checks = class.map(|class| Checks::is(one.place, class, at));
            return Value {
                checks: checks.unwrap_or_default(),
                ..Value::of(terms::builtin("bool", at), at)
            };
        }
        let other = taken_value(left, "right", self.source);
        let is_fixed = one.is_fixed && other.is_fixed;
        let truth = |checks| Value {
            checks,
            ..Value::of(terms::builtin("bool", at), at)
        };
        match operator.as_str() {
            "&&" | "and" => {
                let one = self.checks(one);
                self.scopes.branch();
                self.apply(one.when_false.clone());
                let since = self.right_of(node);
                let one = self.still_holding(one, since);
                let other = self.checks(other);
                truth(one.and(other))
            }
            "||" | "or" => {
                let one = self.checks(one);
                self.scopes.branch();
                self.apply(one.when_true.clone());
                let since = self.right_of(node);
                let one = self.still_holding(one, since);
                let other = self.checks(other);
                truth(one.turned().and(other.turned()).turned())
            }
            "??" => {
                let checks = Checks::is_set(one.place, one.at);
                self.scopes.branch();
                self.apply(checks.when_true);
                let term = terms::without(one.term, terms::null(at), at);
                one_of([Value::of(term, at), other], at)
            }
            "." => Value {
                is_fixed,
                ..Value::of(terms::builtin("string", at), at)
            },
            "===" | "!==" | "==" | "!=" | "<>" => truth(self.compared(&operator, one, other)),
            "<" | ">" | "<=" | ">=" | "xor" => truth(Checks::default()),
            _ => Value::unknown(at),
        }
    }

    fn right_of(&self, node: Node<'t>) -> usize {
        let right = node.child_by_field_name("right");
        right.map_or(node.end_byte(), |right| right.start_byte())
    }

    /// Leaves a gap where a name is made while the program runs.
    pub(super) fn made_name(&mut self, at: Span) {
        self.gap(GapReason::DynamicName, at, None);
    }
}

/// A value that is one of these. One behind which the program does not go on is none.
fn one_of<'t>(values: impl IntoIterator<Item = Value<'t>>, at: Span) -> Value<'t> {
    let going_on = values.into_iter().filter(|value| !value.is_never);
    match terms::union(going_on.map(|value| value.term), at) {
        Some(term) => Value::of(term, at),
        None => Value::never(at),
    }
}

/// The method that a list of two values names, and whether it can be nothing else: the first is an
/// object or a class, and the second a name.
fn method_in<'t>(own: &[Value<'t>]) -> Option<(Term, Literal<'t>, bool)> {
    let [of, name] = own else { return None };
    let name = name.text.filter(|name| is_identifier(name.text))?;
    if let Some(class) = &of.class {
        return Some((class.clone(), name, true));
    }
    if of.text.is_some() || of.is_fixed {
        return None;
    }
    Some((of.term.clone(), name, of.place == Some("this")))
}
