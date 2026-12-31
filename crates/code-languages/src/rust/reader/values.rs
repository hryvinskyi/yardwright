//! Expressions and statements: what they use, and the types of their values.

use tree_sitter::Node;
use yw_code_model::facts::ReferenceRole;
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::names::{PathSoFar, Use, is_kept};
use super::terms::Index;
use super::types::path_with_arguments;
use super::{Gives, Loop, Reader, Undo, only, taken, terms};
use crate::parts::scopes::Reach;
use crate::parts::walk::{Open, Part, Way};
use crate::rust::library::future_of;
use crate::rust::written::Segment;

impl<'t> Reader<'t, '_> {
    /// Enters what opens a scope, parts ways or binds names; none when a node does nothing of it.
    pub(super) fn enter_value(
        &mut self,
        node: Node<'t>,
        field: Option<&'t str>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Option<Way<'t>> {
        let above_node = above.map(|above| above.node);
        let around = above_node.map_or("", |above| above.kind());
        match around {
            "closure_parameters" if node.kind() != "parameter" => {
                let at = self.source.span(node);
                self.bind(node, Some(terms::unknown(at)));
                return Some(Way::Past);
            }
            "match_pattern" if field != Some("condition") => {
                let value = self.matched.last().cloned();
                self.bind(node, value);
                return Some(Way::Past);
            }
            "let_declaration" if field == Some("alternative") => {
                self.scopes.fork();
                self.scopes.branch();
                self.later(Undo::Join { is_whole: false });
            }
            "for_expression" if field == Some("body") => {
                let at = self.source.span(node);
                let value = above.and_then(|above| match above.gave("value") {
                    Some(Gives::Term(term)) => Some(term.clone()),
                    _ => None,
                });
                let value = value.unwrap_or_else(|| terms::unknown(at));
                self.enter_loop();
                self.open(Reach::Block);
                if let Some(pattern) =
                    above_node.and_then(|above| above.child_by_field_name("pattern"))
                {
                    self.bind(pattern, Some(terms::element(value, at)));
                }
            }
            "assignment_expression"
                if field == Some("left") && self.is_read_by_assignment(node, above_node) =>
            {
                return Some(Way::Past);
            }
            _ => {}
        }
        match node.kind() {
            "macro_invocation" => return Some(self.enter_macro(node)),
            "block" => {
                if let Some(place) = self.lookup.outline().opened.get(&node.id()) {
                    self.places.push(*place);
                    self.later(Undo::Place);
                }
                if is_labelled(node) {
                    // It can be left from anywhere in it, as a loop can.
                    self.enter_loop();
                    self.enter_labelled(node);
                }
                self.open(Reach::Block);
            }
            "closure_expression" | "async_block" => self.open(Reach::Closure),
            "if_expression" => {
                self.scopes.fork();
                self.scopes.branch();
                let is_whole = node.child_by_field_name("alternative").is_some();
                self.later(Undo::Join { is_whole });
                // What the condition binds is seen in it and in the first block alone.
                self.open(Reach::Block);
            }
            "else_clause" => {
                let depth = self.depth - 1;
                let is_open =
                    |(at, undo): &mut (usize, Undo)| *at == depth && matches!(undo, Undo::Scope);
                if self.undo.pop_if(is_open).is_some() {
                    self.scopes.close();
                }
                self.scopes.branch();
            }
            "match_block" => {
                let value = above.and_then(|above| match above.gave("value") {
                    Some(Gives::Term(term)) => Some(term.clone()),
                    _ => None,
                });
                let at = self.source.span(node);
                self.matched
                    .push(value.unwrap_or_else(|| terms::unknown(at)));
                self.later(Undo::Matched);
                self.scopes.fork();
                self.later(Undo::Join { is_whole: true });
            }
            "match_arm" => {
                self.scopes.branch();
                self.open(Reach::Block);
            }
            "while_expression" => {
                self.enter_loop();
                self.open(Reach::Block);
                self.enter_labelled(node);
            }
            "for_expression" => self.enter_labelled(node),
            "loop_expression" => {
                self.enter_loop();
                self.enter_labelled(node);
            }
            "field_initializer_list" => {
                let at = self.source.span(node);
                let own = above.and_then(|above| match above.gave("name") {
                    Some(Gives::Path(path)) => Some(path),
                    _ => None,
                });
                let own = match own {
                    Some(path) => self.type_named(path, ReferenceRole::Type, false),
                    None => terms::unknown(at),
                };
                self.built.push(own);
            }
            "assignment_expression"
                if above_node.is_some_and(|above| self.named_arguments.contains(&above.id())) =>
            {
                self.named_arguments.insert(node.id());
            }
            "token_tree" => {
                self.words(node);
                return Some(Way::Past);
            }
            _ => return None,
        }
        Some(Way::Into)
    }

    fn enter_loop(&mut self) {
        self.scopes.enter_loop();
        self.later(Undo::Loop);
    }

    fn enter_labelled(&mut self, node: Node<'t>) {
        let mut cursor = node.walk();
        let label = node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "label");
        self.loops.push(Loop {
            label: label.map(|label| self.source.text(label)),
            gives: None,
            is_left: false,
        });
    }

    /// Whether the assignment itself reads what stands on its left: a local variable, whose type
    /// may come from the value, or the name of an argument of a macro.
    fn is_read_by_assignment(&self, node: Node<'t>, assignment: Option<Node<'t>>) -> bool {
        node.kind() == "identifier"
            && (self.scopes.knows(self.source.text(node))
                || assignment.is_some_and(|own| self.named_arguments.contains(&own.id())))
    }

    pub(super) fn leave_value(
        &mut self,
        mut left: Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Gives<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let source = self.source;
        let term = match node.kind() {
            "identifier" | "self" | "crate" | "super" => {
                return self.leave_name(node, left.field, above);
            }
            "scoped_identifier" => match self.path_with_name(&mut left) {
                Some(path) if is_kept(above, left.field) => return Gives::Path(path),
                Some(path) => self.value_named(&path, Use::Read, at),
                None => terms::unknown(at),
            },
            "generic_function" => {
                if let Some(Gives::Method(..)) = left.gave("function") {
                    return method_with_arguments(left);
                }
                match path_with_arguments(&mut left, "function") {
                    Some(path) if is_kept(above, left.field) => return Gives::Path(path),
                    Some(path) => self.value_named(&path, Use::Read, at),
                    None => terms::unknown(at),
                }
            }
            "field_expression" => return self.leave_field(left, above),
            "call_expression" => self.leave_call(left),
            "arguments" => {
                let first = left.parts.into_iter().next().map(|part| part.gives);
                return first.unwrap_or(Gives::Nothing);
            }
            "await_expression" => terms::awaited(only(&mut left, source), at),
            "try_expression" => terms::element(only(&mut left, source), at),
            "reference_expression" => taken(&mut left, "value", source),
            "unary_expression" if starts_with(node, "*") => terms::assumed(only(&mut left, source)),
            "parenthesized_expression" => return first(left),
            "binary_expression" if is_comparison(node) => terms::builtin("bool", at),
            "tuple_expression" => terms::tuple(values(left, at), at),
            "array_expression" => {
                let element = values(left, at).into_iter().next();
                terms::slice(element.unwrap_or_else(|| terms::unknown(at)), at)
            }
            "unit_expression" | "assignment_expression" | "compound_assignment_expr" => {
                if node.kind() == "assignment_expression" {
                    self.assign(node, &mut left);
                }
                terms::builtin("()", at)
            }
            "integer_literal" | "float_literal" | "string_literal" | "raw_string_literal"
            | "char_literal" | "boolean_literal" => {
                if above.is_some_and(|above| above.node.kind() == "type_arguments") {
                    return Gives::Nothing;
                }
                literal(node.kind(), self.source.text(node), at)
            }
            "type_cast_expression" => taken(&mut left, "type", source),
            "index_expression" => index(left, at),
            "field_initializer" | "shorthand_field_initializer" => {
                self.initialized(node);
                return Gives::Nothing;
            }
            "field_initializer_list" => self.built.pop().unwrap_or_else(|| terms::unknown(at)),
            "struct_expression" => taken(&mut left, "body", source),
            "return_expression" | "continue_expression" => {
                self.scopes.leave();
                return Gives::Never;
            }
            "break_expression" => {
                self.leave_loop_by(left);
                return Gives::Never;
            }
            "expression_statement" => {
                let is_statement = self.source.text(node).ends_with(';');
                let gives = first(left);
                let is_dropped = is_statement && !matches!(gives, Gives::Never);
                return if is_dropped { Gives::Nothing } else { gives };
            }
            "let_declaration" => return self.leave_let(left),
            "let_condition" => {
                let value = taken(&mut left, "value", source);
                if let Some(pattern) = node.child_by_field_name("pattern") {
                    self.bind(pattern, Some(value));
                }
                terms::builtin("bool", at)
            }
            "let_chain" => terms::builtin("bool", at),
            "block" if is_labelled(node) => {
                let given = self.loops.pop().filter(|own| own.is_left);
                let last = block(left, at);
                return match (given, last) {
                    (None, last) => last,
                    (Some(own), last) => {
                        let given = own.gives.or_else(|| last.term());
                        Gives::Term(given.unwrap_or_else(|| terms::builtin("()", at)))
                    }
                };
            }
            "block" => return block(left, at),
            "else_clause" | "unsafe_block" | "const_block" | "match_arm" => {
                return left.parts.pop().map_or(Gives::Nothing, |part| part.gives);
            }
            "if_expression" => {
                let is_whole = node.child_by_field_name("alternative").is_some();
                if !is_whole {
                    return Gives::Term(terms::builtin("()", at));
                }
                left.parts.retain(|part| part.field != Some("condition"));
                return any(left.parts);
            }
            "match_block" => return any(left.parts),
            "match_expression" => {
                return left
                    .parts
                    .pop()
                    .filter(|part| part.field == Some("body"))
                    .map_or(Gives::Nothing, |part| part.gives);
            }
            "loop_expression" => {
                return match self.loops.pop() {
                    Some(own) if own.is_left => {
                        Gives::Term(own.gives.unwrap_or_else(|| terms::builtin("()", at)))
                    }
                    _ => Gives::Never,
                };
            }
            "while_expression" | "for_expression" => {
                self.loops.pop();
                terms::builtin("()", at)
            }
            "async_block" => {
                let result = first(left).term().unwrap_or_else(|| terms::unknown(at));
                terms::stated(future_of(result), at)
            }
            "closure_expression" => closure(left, at),
            "parameter" => {
                self.leave_parameter(left, above);
                return Gives::Nothing;
            }
            "self_parameter" => {
                self.leave_self(node, above);
                return Gives::Nothing;
            }
            "macro_invocation" => return self.leave_macro(node),
            "unary_expression" | "binary_expression" | "range_expression" | "yield_expression"
            | "try_block" | "gen_block" | "metavariable" => terms::unknown(at),
            _ => return Gives::Nothing,
        };
        Gives::Term(term)
    }

    fn leave_name(
        &mut self,
        node: Node<'t>,
        field: Option<&str>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Gives<'t> {
        let at = self.source.span(node);
        let Some(name) = Segment::of(node, self.source) else {
            self.gap(
                GapReason::GrammarError,
                node,
                Some("the name is longer than is kept"),
            );
            return Gives::Term(terms::unknown(at));
        };
        if is_kept(above, field) {
            return Gives::Path(PathSoFar::of(name));
        }
        if name.name == "self" {
            return Gives::Term(self.read_local("self", at));
        }
        Gives::Term(self.value_named(&PathSoFar::of(name), Use::Read, at))
    }

    fn leave_field(
        &mut self,
        mut left: Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) -> Gives<'t> {
        let node = left.node;
        let at = self.source.span(node);
        let receiver = taken(&mut left, "value", self.source);
        let name = node.child_by_field_name("field");
        let Some(name) = name.and_then(|name| Segment::of(name, self.source)) else {
            return Gives::Term(terms::unknown(at));
        };
        let is_function = left.field == Some("function");
        if is_function && above.is_some() {
            return Gives::Method(receiver, name, Vec::new());
        }
        let position = name.name.parse::<usize>().ok();
        if terms::tuple_parts(&receiver).is_none() {
            self.refer_to_member(ReferenceRole::Field, name, receiver.clone());
        }
        Gives::Term(match position {
            Some(position) => terms::part(receiver, position, at),
            None => terms::member(receiver, name.name, at),
        })
    }

    fn leave_call(&mut self, left: Open<'t, Gives<'t>>) -> Term {
        let at = self.source.span(left.node);
        let mut called = None;
        let mut first = None;
        for part in left.parts {
            match part.field {
                Some("function") => called = Some(part.gives),
                Some("arguments") => first = part.gives.term(),
                _ => {}
            }
        }
        match called {
            Some(Gives::Path(path)) => self.value_named(&path, Use::Call(first), at),
            Some(Gives::Method(receiver, name, arguments)) => {
                self.refer_to_member(ReferenceRole::Call, name, receiver.clone());
                terms::called(receiver, name.name, arguments, at)
            }
            Some(Gives::Term(Term {
                kind: TermKind::Function { result },
                ..
            })) => *result,
            _ => terms::unknown(at),
        }
    }

    /// Gives a local variable its value. One that has a type keeps it, since no variable of Rust
    /// changes its type.
    fn assign(&mut self, node: Node<'t>, left: &mut Open<'t, Gives<'t>>) {
        let value = taken(left, "right", self.source);
        let own = node.child_by_field_name("left");
        let Some(own) = own.filter(|own| own.kind() == "identifier") else {
            return;
        };
        let name = self.source.text(own);
        if self.named_arguments.contains(&node.id()) || !self.scopes.knows(name) {
            return;
        }
        let is_known = self
            .scopes
            .get(name)
            .is_some_and(|term| !matches!(term.kind, TermKind::Unknown(_)));
        if !is_known {
            self.scopes.assign(name, value);
        }
        self.read_local(name, self.source.span(own));
    }

    /// States the field that a value is given for.
    fn initialized(&mut self, node: Node<'t>) {
        let mut cursor = node.walk();
        let name = node.child_by_field_name("field").or_else(|| {
            node.named_children(&mut cursor)
                .find(|child| child.kind() == "identifier")
        });
        let name = name.and_then(|name| Segment::of(name, self.source));
        if let (Some(name), Some(receiver)) = (name, self.built.last().cloned()) {
            self.refer_to_member(ReferenceRole::Field, name, receiver);
        }
    }

    fn leave_loop_by(&mut self, left: Open<'t, Gives<'t>>) {
        self.scopes.leave();
        let mut cursor = left.node.walk();
        let label = left
            .node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "label")
            .map(|label| self.source.text(label));
        let given = first(left).term();
        let own = self
            .loops
            .iter_mut()
            .rev()
            .find(|own| label.is_none() || own.label == label);
        if let Some(own) = own {
            own.is_left = true;
            own.gives = own.gives.take().or(given);
        }
    }

    fn leave_let(&mut self, mut left: Open<'t, Gives<'t>>) -> Gives<'t> {
        let node = left.node;
        let ends = matches!(left.gave("value"), Some(Gives::Never));
        let has_value = node.child_by_field_name("value").is_some();
        let has_type = node.child_by_field_name("type").is_some();
        let mut term = has_type.then(|| taken(&mut left, "type", self.source));
        // `let x: _` says no more than the value does.
        let is_open = |term: &Term| term.kind == TermKind::Unknown(GapReason::UnknownReceiver);
        if term.as_ref().is_none_or(is_open) && has_value {
            term = Some(taken(&mut left, "value", self.source));
        }
        if let Some(pattern) = node.child_by_field_name("pattern") {
            self.bind(pattern, term);
        }
        if ends { Gives::Never } else { Gives::Nothing }
    }

    fn leave_parameter(
        &mut self,
        mut left: Open<'t, Gives<'t>>,
        above: Option<&Open<'t, Gives<'t>>>,
    ) {
        let is_of_closure = above.is_some_and(|above| above.node.kind() == "closure_parameters");
        let is_own = above.is_some_and(|above| self.parameters.contains(&above.node.id()));
        let Some(pattern) = left.node.child_by_field_name("pattern") else {
            return;
        };
        if !is_own && !is_of_closure {
            // The parameters of a type of functions bind nothing.
            return;
        }
        let term = taken(&mut left, "type", self.source);
        if is_own {
            let name = self.source.name(pattern).unwrap_or("_").to_owned();
            self.state_parameter(name, term.clone());
        }
        self.bind(pattern, Some(term));
    }

    fn leave_self(&mut self, node: Node<'t>, above: Option<&Open<'t, Gives<'t>>>) {
        if !above.is_some_and(|above| self.parameters.contains(&above.node.id())) {
            return;
        }
        let mut cursor = node.walk();
        let own = node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "self");
        let Some(own) = own else { return };
        let at = self.source.span(own);
        let term = terms::stated(TermKind::This, at);
        self.state_parameter("self".to_owned(), term.clone());
        self.scopes.bind("self", Some(term.clone()));
        self.state_local("self", at, term);
    }
}

/// What the only child gave that has no field.
fn first<'t>(left: Open<'t, Gives<'t>>) -> Gives<'t> {
    let first = left.parts.into_iter().next();
    first.map_or(Gives::Nothing, |part| part.gives)
}

/// The types of the elements of a list.
fn values(left: Open<'_, Gives<'_>>, at: Span) -> Vec<Term> {
    left.parts
        .into_iter()
        .map(|part| part.gives.term().unwrap_or_else(|| terms::unknown(at)))
        .collect()
}

/// The type of one of several ways: the first that is known, since all have one type.
fn any<'t>(parts: Vec<Part<'t, Gives<'t>>>) -> Gives<'t> {
    let mut given = Gives::Never;
    for part in parts {
        let is_known = matches!(&given, Gives::Term(term)
            if !matches!(term.kind, TermKind::Unknown(_)));
        let is_way = !matches!(part.gives, Gives::Never);
        if is_way && !is_known {
            given = part.gives;
        }
    }
    given
}

/// What a block gives: its last expression, unless something in it ends the way.
fn block<'t>(left: Open<'t, Gives<'t>>, at: Span) -> Gives<'t> {
    if left
        .parts
        .iter()
        .any(|part| matches!(part.gives, Gives::Never))
    {
        return Gives::Never;
    }
    let last = left.parts.into_iter().next_back();
    let last = last.and_then(|part| part.gives.term());
    Gives::Term(last.unwrap_or_else(|| terms::builtin("()", at)))
}

/// A function written as a value.
fn closure(mut left: Open<'_, Gives<'_>>, at: Span) -> Term {
    let gave = |left: &mut Open<'_, Gives<'_>>, field| {
        let part = left.parts.iter_mut().find(|part| part.field == Some(field));
        part.and_then(|part| std::mem::replace(&mut part.gives, Gives::Nothing).term())
    };
    let result = gave(&mut left, "return_type").or_else(|| gave(&mut left, "body"));
    let result = result.unwrap_or_else(|| terms::unknown(at));
    terms::function(result, at, Origin::Inferred)
}

/// What a value gives behind `[` and `]`.
fn index(left: Open<'_, Gives<'_>>, at: Span) -> Term {
    let mut parts = left.parts.into_iter();
    let value = parts.next().and_then(|part| part.gives.term());
    let index = parts.next().map(|part| part.node.kind());
    let index = match index {
        Some("integer_literal") => Index::Number,
        Some("range_expression") => Index::Range,
        _ => Index::Any,
    };
    let value = value.unwrap_or_else(|| terms::unknown(at));
    terms::indexed(value, index, at)
}

/// Whether a block has a name by which it can be left.
fn is_labelled(block: Node<'_>) -> bool {
    starts_with(block, "label")
}

fn starts_with(node: Node<'_>, sign: &str) -> bool {
    node.child(0).is_some_and(|child| child.kind() == sign)
}

fn is_comparison(node: Node<'_>) -> bool {
    node.child_by_field_name("operator").is_some_and(|own| {
        matches!(
            own.kind(),
            "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||"
        )
    })
}

/// The type of a literal.
fn literal(kind: &str, written: &str, at: Span) -> Term {
    let ending = |types: &[&'static str], open: &'static str| {
        let own = types.iter().find(|name| written.ends_with(**name));
        terms::builtin(own.copied().unwrap_or(open), at)
    };
    match kind {
        "integer_literal" if written.starts_with("0x") => ending(INTEGERS, "{integer}"),
        "integer_literal" => {
            if written.ends_with("f32") || written.ends_with("f64") {
                ending(FLOATS, "{float}")
            } else {
                ending(INTEGERS, "{integer}")
            }
        }
        "float_literal" => ending(FLOATS, "{float}"),
        "boolean_literal" => terms::builtin("bool", at),
        "char_literal" if written.starts_with('b') => terms::builtin("u8", at),
        "char_literal" => terms::builtin("char", at),
        _ if written.starts_with('b') => terms::slice(terms::builtin("u8", at), at),
        _ if written.starts_with('c') => terms::unknown(at),
        _ => terms::builtin("str", at),
    }
}

const INTEGERS: &[&str] = &[
    "usize", "isize", "u128", "i128", "u64", "i64", "u32", "i32", "u16", "i16", "u8", "i8",
];

const FLOATS: &[&str] = &["f32", "f64"];

/// A method with the types behind its name.
fn method_with_arguments<'t>(left: Open<'t, Gives<'t>>) -> Gives<'t> {
    let mut method = Gives::Nothing;
    let mut arguments = Vec::new();
    for part in left.parts {
        match part.gives {
            Gives::Terms(terms) => arguments = terms,
            own @ Gives::Method(..) => method = own,
            Gives::Nothing | Gives::Never | Gives::Term(_) | Gives::Path(_) | Gives::Bounds(_) => {}
        }
    }
    if let Gives::Method(_, _, given) = &mut method {
        *given = arguments;
    }
    method
}
