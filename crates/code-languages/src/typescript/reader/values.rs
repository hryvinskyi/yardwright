//! What an expression gives.

use tree_sitter::Node;
use yw_code_model::facts::NamePath;
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::functions::Receiver;
use super::names::Within;
use super::{Left, Reader, terms};
use crate::parts::checks::Checks;
use crate::typescript::comments::Comment;
use crate::typescript::written::{
    Fixed, first_child, fixed, is_const_assertion, member_name, named_children,
};

/// A member of a variable, by which the variants of its type may be told apart.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tag<'t> {
    pub(super) of: &'t str,
    pub(super) member: &'t str,
    pub(super) at: Span,
}

/// What is known of a value.
#[derive(Debug, Clone)]
pub(in crate::typescript) struct Value<'t> {
    pub(super) term: Term,
    pub(super) at: Span,
    /// The variable that it is read from.
    pub(super) place: Option<&'t str>,
    /// Whether that is one of a function, for which no reference stands.
    pub(super) is_local: bool,
    pub(super) checks: Checks<'t>,
    pub(super) fixed: Option<Fixed<'t>>,
    pub(super) tag: Option<Tag<'t>>,
    /// The variable whose kind it is the name of, as `typeof x` gives it.
    pub(super) kind_of: Option<&'t str>,
    /// What calling it gives; none when the text does not tell what runs.
    pub(super) called: Option<Term>,
    /// Whether that is what using this very name or member gives, so that the types which a call writes
    /// stand for the parameters of what it leads to.
    pub(super) takes_types: bool,
    /// The index that it is taken by, when only a run tells what that is.
    pub(super) asked: Option<Span>,
    /// A name that nothing in the file declares.
    pub(super) foreign: Option<&'t str>,
    /// The type without the `null` that a `?.` before it adds.
    pub(super) bare: Option<Term>,
    pub(super) within: Option<Within>,
    /// The module that waiting for it gives.
    pub(super) promised: Option<Within>,
    pub(super) listed: Option<Listed>,
    /// Whether it is taken apart into the list that it stands in.
    pub(super) is_spread: bool,
}

/// The values of a list that is written out.
#[derive(Debug, Clone)]
pub(super) struct Listed {
    /// Those whose places are known, which no list that is spread and no empty place stands before.
    first: Vec<Term>,
    /// What any place behind them may hold; none when the list ends there.
    behind: Option<Term>,
}

impl Listed {
    /// The value at a place.
    pub(super) fn at(&self, index: usize) -> Option<Term> {
        self.first.get(index).or(self.behind.as_ref()).cloned()
    }

    /// The value at a place or at any behind it.
    pub(super) fn from(&self, index: usize, at: Span) -> Option<Term> {
        let known = self.first.iter().skip(index);
        terms::union(known.chain(&self.behind).cloned(), at)
    }
}

impl<'t> Value<'t> {
    pub(super) const fn of(term: Term, at: Span) -> Self {
        Self {
            term,
            at,
            place: None,
            is_local: false,
            checks: Checks {
                when_true: Vec::new(),
                when_false: Vec::new(),
            },
            fixed: None,
            tag: None,
            kind_of: None,
            called: None,
            takes_types: false,
            asked: None,
            foreign: None,
            bare: None,
            within: None,
            promised: None,
            listed: None,
            is_spread: false,
        }
    }

    pub(super) fn unknown(at: Span) -> Self {
        Self::of(terms::unknown(at), at)
    }

    /// Says what calling it gives by its type, when a name is what it is called by.
    pub(super) fn is_called_by(&mut self, name: &NamePath) {
        let called = terms::called(&self.term, self.at);
        self.takes_types = terms::is_result_of(&called, name);
        self.called = Some(called);
    }

    /// The same value with the types that are written behind it.
    pub(super) fn given(self, arguments: Vec<Term>) -> Self {
        if !self.takes_types || arguments.is_empty() {
            return self;
        }
        let called = self.called.map(|own| terms::called_with(own, arguments));
        Self {
            called,
            takes_types: false,
            ..self
        }
    }

    /// What is known of a value that a check or a cast stands between and its variable.
    fn with_type(self, term: Term, at: Span) -> Self {
        Self {
            called: self.called,
            asked: self.asked,
            within: self.within,
            ..Self::of(term, at)
        }
    }
}

/// Takes the value that the child in a field gave.
pub(super) fn taken<'t>(left: &mut Left<'t>, field: &str) -> Option<Value<'t>> {
    let at = left
        .parts
        .iter()
        .position(|part| part.field == Some(field))?;
    Some(*left.parts.remove(at).gives)
}

impl<'t> Reader<'t, '_> {
    /// The value that the child in a field gave; one of which nothing is known when it gave none.
    pub(super) fn taken_value(&self, left: &mut Left<'t>, field: &str) -> Value<'t> {
        let node = left.node.child_by_field_name(field).unwrap_or(left.node);
        taken(left, field).unwrap_or_else(|| Value::unknown(self.source.span(node)))
    }

    /// The value of the last child that gave one.
    fn last_value(&self, left: &mut Left<'t>) -> Value<'t> {
        let last = left.parts.pop().map(|part| *part.gives);
        last.unwrap_or_else(|| Value::unknown(self.source.span(left.node)))
    }

    /// What an expression gives, once its parts are known.
    pub(super) fn value(&mut self, left: &mut Left<'t>) -> Option<Value<'t>> {
        let node = left.node;
        let at = self.source.span(node);
        let builtin = |name| Value {
            fixed: fixed(node, self.source),
            ..Value::of(terms::builtin(name, at), at)
        };
        Some(match node.kind() {
            "parenthesized_expression" => {
                let own = Value {
                    at,
                    // The program goes on behind the bracket, also when a `?.` in it gave nothing.
                    bare: None,
                    ..self.last_value(left)
                };
                match self.casts.remove(&node.id()) {
                    Some(term) => own.with_type(term, at),
                    None => own,
                }
            }
            "sequence_expression" | "satisfies_expression" => Value {
                at,
                ..self.last_value(left)
            },
            "instantiation_expression" => {
                let own = self.last_value(left).given(self.type_arguments(node));
                Value { at, ..own }
            }
            "as_expression" | "type_assertion" => {
                let own = self.last_value(left);
                let types = named_children(node);
                let stated = if node.kind() == "as_expression" {
                    if is_const_assertion(node, self.source) {
                        return Some(own);
                    }
                    types.last().copied()
                } else {
                    types.first().copied().and_then(first_child)
                };
                let term = stated.map(|own| terms::assumed(self.type_at(own)));
                own.with_type(term.unwrap_or_else(|| terms::unknown(at)), at)
            }
            "non_null_expression" => {
                let own = self.last_value(left);
                let term = if terms::is_deferred(&own.term) {
                    terms::assumed(terms::there(own.term.clone(), at))
                } else {
                    own.term.clone()
                };
                own.with_type(term, at)
            }
            "string" | "template_string" => builtin("string"),
            "number" => builtin("number"),
            "true" => builtin("true"),
            "false" => builtin("false"),
            "regex" => Value::of(terms::nameless("RegExp", Vec::new(), at), at),
            "null" | "undefined" => Value {
                fixed: Some(Fixed::Null),
                ..Value::of(terms::null(at), at)
            },
            "this" => Value::of(self.receiver(at), at),
            "super" => {
                let parent = terms::stated(TermKind::Parent, at);
                Value::of(
                    match self.receivers.last() {
                        Some(Receiver::Class) => terms::class(parent),
                        Some(Receiver::Object) => parent,
                        Some(Receiver::Nobody) | None => terms::unknown(at),
                    },
                    at,
                )
            }
            "array" => self.array(left),
            "spread_element" => Value {
                is_spread: true,
                ..self.last_value(left)
            },
            "object"
            | "yield_expression"
            | "meta_property"
            | "jsx_element"
            | "jsx_self_closing_element"
            | "jsx_fragment" => Value::unknown(at),
            "member_expression" => self.member(left),
            "subscript_expression" => self.subscript(left),
            "call_expression" => self.call(left),
            "new_expression" => self.creation(left),
            "await_expression" => {
                let own = self.last_value(left);
                Value {
                    within: own.promised,
                    ..Value::of(self.awaited(own.term, at), at)
                }
            }
            "ternary_expression" => {
                let one = self.taken_value(left, "consequence");
                let other = self.taken_value(left, "alternative");
                one_of([one.term, other.term], at)
            }
            "unary_expression" => self.unary(left),
            "binary_expression" => self.binary(left),
            "assignment_expression" => {
                let value = self.taken_value(left, "right");
                self.assigned(node, value)
            }
            "augmented_assignment_expression" => {
                let value = self.augmented(left);
                self.assigned(node, value)
            }
            "update_expression" => {
                let number = Value::of(terms::builtin("number", at), at);
                if let Some(target) = node.child_by_field_name("argument") {
                    self.assign_to(target, &number);
                }
                number
            }
            _ => return None,
        })
    }

    /// What `this` is here.
    pub(super) fn receiver(&self, at: Span) -> Term {
        let this = terms::stated(TermKind::This, at);
        match self.receivers.last() {
            Some(Receiver::Object) => this,
            Some(Receiver::Class) => terms::class(this),
            Some(Receiver::Nobody) | None => terms::unknown(at),
        }
    }

    /// Notes the type that a comment before the brackets gives to the value in them.
    pub(super) fn hear_cast(&mut self, node: Node<'t>, comment: &Comment<'t>) {
        let said = self.hear(|source, meaning| comment.stated(source, meaning));
        self.casts.extend(said.map(|said| (node.id(), said)));
    }

    fn array(&self, left: &mut Left<'t>) -> Value<'t> {
        let at = self.source.span(left.node);
        let (mut own, mut first) = (Vec::new(), Vec::new());
        let (mut place, mut is_known) = (0, true);
        let mut cursor = left.node.walk();
        let mut parts = left.parts.drain(..).peekable();
        for child in left.node.children(&mut cursor) {
            place += usize::from(child.kind() == ",");
            let Some(part) = parts.next_if(|part| part.node == child) else {
                continue;
            };
            let value = *part.gives;
            is_known &= !value.is_spread && place == own.len();
            let term = if value.is_spread {
                terms::element(&value.term, value.at)
            } else {
                value.term
            };
            first.extend(is_known.then(|| term.clone()));
            own.push(term);
        }
        // A comma may stand behind the last value.
        is_known &= place <= own.len();
        let held = terms::union(own, at);
        // In JavaScript nothing keeps it from being given something else later.
        let held = if self.file.hears {
            held.map(terms::inferred)
        } else {
            held
        };
        let term = held.map_or_else(
            || terms::nameless("Array", Vec::new(), at),
            |held| terms::array_of(held, at),
        );
        let behind = (!is_known).then(|| terms::inferred(terms::element(&term, at)));
        Value {
            listed: Some(Listed { first, behind }),
            ..Value::of(term, at)
        }
    }

    fn unary(&self, left: &mut Left<'t>) -> Value<'t> {
        let at = self.source.span(left.node);
        let operator = self.operator(left.node);
        let of = self.taken_value(left, "argument");
        match operator {
            "!" => Value {
                checks: self.checks(&of).turned(),
                ..Value::of(terms::builtin("boolean", at), at)
            },
            "typeof" => Value {
                kind_of: of.place,
                ..Value::of(terms::builtin("string", at), at)
            },
            "delete" => Value::of(terms::builtin("boolean", at), at),
            "void" => Value::of(terms::null(at), at),
            _ => Value::of(terms::builtin("number", at), at),
        }
    }

    /// The value behind `+=`, `??=` and the like.
    fn augmented(&self, left: &mut Left<'t>) -> Value<'t> {
        let at = self.source.span(left.node);
        let operator = self.operator(left.node);
        let before = self.taken_value(left, "left").term;
        let right = self.taken_value(left, "right").term;
        match operator {
            "??=" => one_of([terms::without(before, terms::null(at), at), right], at),
            "||=" => one_of([terms::without(before, terms::falsy(at), at), right], at),
            "&&=" => one_of([before, right], at),
            _ => Value::unknown(at),
        }
    }

    fn binary(&mut self, left: &mut Left<'t>) -> Value<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let one = self.taken_value(left, "left");
        let other = self.taken_value(left, "right");
        let truth = |checks| Value {
            checks,
            ..Value::of(terms::builtin("boolean", at), at)
        };
        match self.operator(node) {
            "&&" => {
                let own = self.checks(&one);
                self.next_way(own.when_false.clone());
                let own = self.still_holding(own, self.right_of(node));
                let checks = own.and(self.checks(&other));
                Value {
                    checks,
                    ..one_of([terms::null(at), other.term], at)
                }
            }
            "||" => {
                let own = self.checks(&one);
                self.next_way(own.when_true.clone());
                let own = self.still_holding(own, self.right_of(node));
                let checks = own.turned().and(self.checks(&other).turned()).turned();
                let there = terms::without(one.term, terms::falsy(at), at);
                Value {
                    checks,
                    ..one_of([there, other.term], at)
                }
            }
            "??" => {
                self.next_way(Checks::is_set(one.place, one.at).when_true);
                let there = terms::without(one.term, terms::null(at), at);
                one_of([there, other.term], at)
            }
            "instanceof" => {
                let class = terms::instance(&other.term, Vec::new(), at);
                let checks = class.map(|class| Checks::is(one.place, class, at));
                truth(checks.unwrap_or_default())
            }
            "in" => truth(self.told_by_member(&one, &other)),
            operator @ ("===" | "!==" | "==" | "!=") => {
                truth(self.compared(operator, &one, &other))
            }
            "<" | ">" | "<=" | ">=" => truth(Checks::default()),
            _ => Value::unknown(at),
        }
    }

    fn right_of(&self, node: Node<'t>) -> usize {
        let right = node.child_by_field_name("right");
        right.map_or(node.end_byte(), |right| right.start_byte())
    }

    /// The name of a member, and where it stands without its quotes.
    pub(super) fn member_name(&self, node: Node<'t>) -> Option<(&'t str, Span)> {
        let own = member_name(node, self.source)?;
        let at = self.source.between(own.start, own.start + own.text.len());
        Some((own.text, at))
    }
}

/// A value that is of one of these types.
fn one_of<'t>(all: impl IntoIterator<Item = Term>, at: Span) -> Value<'t> {
    let term = terms::union(all, at);
    Value::of(term.unwrap_or_else(|| terms::unknown(at)), at)
}
