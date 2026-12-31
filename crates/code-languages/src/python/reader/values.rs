//! What expressions give.

use tree_sitter::Node;
use yw_code_model::facts::ModuleRef;
use yw_code_model::place::Span;
use yw_code_model::terms::{MOST_TERM_NODES, Origin, Term, TermKind};

use super::super::terms;
use super::super::written::{only, parts as written_parts};
use super::Reader;
use crate::parts::walk::{Open, Part};

/// How many parts of a tuple or of the arguments of a call are told apart.
const MOST_ITEMS: usize = 64;

/// What an expression gives.
#[derive(Debug, Clone)]
pub(in crate::python) struct Value {
    pub(super) term: Term,
    /// What calling it gives, when that is told apart from calling a value of its type.
    pub(super) called: Option<Term>,
    /// The module that it is, when the text says so.
    pub(super) module: Option<ModuleRef>,
    /// The values of its parts: those of a tuple and of a list of arguments.
    pub(super) items: Vec<Value>,
    /// Whether an annotation states the type.
    pub(super) is_annotated: bool,
    /// Whether it is what `globals()` and its like give: the names of a place.
    pub(super) is_namespace: bool,
    /// Whether an operator made it of something that is not of the language.
    pub(super) is_operated: bool,
}

impl Value {
    pub(super) fn of(term: Term) -> Self {
        Self {
            term,
            called: None,
            module: None,
            items: Vec::new(),
            is_annotated: false,
            is_namespace: false,
            is_operated: false,
        }
    }

    pub(super) fn unknown(at: Span) -> Self {
        Self::of(terms::unknown(at))
    }
}

/// The terms of the values that a node gave.
fn terms_of(parts: Vec<Part<'_, Value>>) -> Vec<Term> {
    parts.into_iter().map(|part| part.gives.term).collect()
}

impl<'t> Reader<'t, '_> {
    /// What a node gives to the one around it.
    pub(super) fn gives(
        &mut self,
        left: Open<'t, Value>,
        above: Option<&Open<'t, Value>>,
    ) -> Option<Value> {
        let node = left.node;
        let at = self.source.span(node);
        let value = match node.kind() {
            "identifier" => self.identifier(node, left.field, above),
            "attribute" => self.attribute(left, above),
            "call" => self.call(left, above),
            "string" | "concatenated_string" => Value::of(terms::builtin("str", at)),
            "integer" => Value::of(terms::builtin("int", at)),
            "float" => Value::of(terms::builtin("float", at)),
            "true" | "false" | "comparison_operator" | "not_operator" => {
                Value::of(terms::builtin("bool", at))
            }
            "none" => Value::of(terms::null(at)),
            // What it puts in is any of the values that it goes through.
            "list_splat" => {
                let of = left.parts.first();
                let term = of.map(|of| terms::element(&of.gives.term, at));
                Value::of(term.unwrap_or_else(|| terms::unknown(at)))
            }
            "list" => self.written_out("list", left, at),
            "set" => self.written_out("set", left, at),
            "tuple" | "expression_list" => self.written_out("tuple", left, at),
            "dictionary" => self.dictionary(left, at),
            "pair" => Value {
                items: left.parts.into_iter().map(|part| part.gives).collect(),
                ..Value::unknown(at)
            },
            "argument_list" => {
                let items = left.parts.into_iter().map(|part| part.gives);
                Value {
                    items: items.take(MOST_ITEMS).collect(),
                    ..Value::unknown(at)
                }
            }
            "parenthesized_expression" | "keyword_argument" | "with_item" | "dictionary_splat" => {
                if node.kind() == "with_item" {
                    self.forget_checks();
                }
                let part = left.parts.into_iter().next_back();
                part.map_or_else(|| Value::unknown(at), |part| part.gives)
            }
            "subscript" => self.subscript(left),
            "await" => {
                self.forget_checks();
                let of = left.parts.first();
                let term = of.map_or_else(
                    || terms::unknown(at),
                    |of| terms::awaited(&of.gives.term, at),
                );
                Value::of(term)
            }
            "boolean_operator" => one_of(left.parts, at),
            "conditional_expression" => {
                // The condition stands in the middle and gives nothing of the result.
                let condition = written_parts(node).into_iter().nth(1);
                let sides = left.parts.into_iter();
                let sides = sides.filter(|side| Some(side.node) != condition);
                one_of(sides.collect(), at)
            }
            "binary_operator" | "unary_operator" => operated(node, &terms_of(left.parts), at),
            "decorator" => {
                self.decorates(&left);
                return None;
            }
            // A decorator is called with what stands under it, what is above a class is told of it, and
            // what a `with` entered is left at its end.
            "decorated_definition" | "class_definition" | "with_statement" => {
                self.forget_checks();
                return None;
            }
            "augmented_assignment" => {
                self.augment(left);
                return None;
            }
            "delete_statement" => {
                self.remove(node);
                return None;
            }
            "as_pattern" => self.as_pattern(left, above),
            "named_expression" => self.walrus(left),
            "assignment" => self.assign(left),
            "return_statement" => {
                self.returned(left.parts.into_iter().next().map(|part| part.gives), at);
                return None;
            }
            "raise_statement" | "break_statement" | "continue_statement" => {
                self.scopes.leave();
                return None;
            }
            "assert_statement" => {
                self.asserted(node);
                return None;
            }
            "yield" => {
                self.forget_checks();
                if let Some(frame) = self.frames.last_mut() {
                    frame.yields = true;
                }
                Value::unknown(at)
            }
            "lambda" => {
                let body = left.gave("body");
                let body = body.map_or_else(|| terms::unknown(at), |body| body.term.clone());
                Value::of(terms::function(body, at, Origin::Inferred))
            }
            "list_comprehension" => self.comprehended("list", left, at),
            "set_comprehension" => self.comprehended("set", left, at),
            "generator_expression" => self.comprehended("Generator", left, at),
            "dictionary_comprehension" => {
                let pair = left.gave("body").map(|pair| pair.items.clone());
                let held = pair.unwrap_or_default().into_iter();
                let held = held.map(|one| vec![one.term]).collect();
                Value::of(terms::collection("dict", held, at))
            }
            _ => return None,
        };
        Some(value)
    }

    /// What a `return` gives, and the end of the way that it stands on.
    fn returned(&mut self, value: Option<Value>, at: Span) {
        if let Some(frame) = self.frames.last_mut()
            && frame.returns.len() <= MOST_TERM_NODES
        {
            let term = value.map_or_else(|| terms::null(at), |value| value.term);
            frame.returns.push(term);
        }
        self.scopes.leave();
    }

    /// What an assertion says holds behind it, as far as a program that runs without it allows.
    fn asserted(&mut self, statement: Node<'t>) {
        if let Some(condition) = only(statement) {
            let checks = self.checks(condition).assumed();
            self.apply(&checks);
        }
    }

    fn written_out(&mut self, kind: &str, left: Open<'t, Value>, at: Span) -> Value {
        // How many values a star puts in is not told, nor where those behind it stand.
        let mut parts = left.parts.iter();
        let star = parts.position(|part| part.node.kind() == "list_splat");
        let mut items: Vec<Value> = left.parts.into_iter().map(|part| part.gives).collect();
        let held: Vec<Term> = items.iter().map(|item| item.term.clone()).collect();
        let term = if star.is_some() && kind == "tuple" {
            let any = terms::union(held, at);
            terms::tuple_of_any(any.unwrap_or_else(|| terms::unknown(at)), at)
        } else if held.is_empty() {
            terms::collection(kind, Vec::new(), at)
        } else {
            terms::collection(kind, vec![held], at)
        };
        items.truncate(star.unwrap_or(MOST_ITEMS).min(MOST_ITEMS));
        Value {
            items,
            ..Value::of(term)
        }
    }

    fn comprehended(&mut self, kind: &str, left: Open<'t, Value>, at: Span) -> Value {
        let body = left.gave("body").map(|body| vec![body.term.clone()]);
        Value::of(terms::collection(kind, body.into_iter().collect(), at))
    }

    fn dictionary(&mut self, left: Open<'t, Value>, at: Span) -> Value {
        let (mut keys, mut values) = (Vec::new(), Vec::new());
        for pair in left.parts {
            if pair.node.kind() == "dictionary_splat" {
                keys.push(terms::element(&pair.gives.term, at));
                values.push(terms::item(&pair.gives.term, terms::Key::Other, at));
                continue;
            }
            let mut items = pair.gives.items.into_iter();
            if let (Some(key), Some(value)) = (items.next(), items.next()) {
                keys.push(key.term);
                values.push(value.term);
            }
        }
        let held = if keys.is_empty() {
            Vec::new()
        } else {
            vec![keys, values]
        };
        Value::of(terms::collection("dict", held, at))
    }
}

/// What `+` and its like give, of texts and of whole numbers, as an expression writes one or an
/// assignment such as `+=`. What they make of anything that is not of the language is told by
/// nothing, as its class may give whatever it likes.
pub(super) fn operated(node: Node<'_>, parts: &[Term], at: Span) -> Value {
    let operator = node.child_by_field_name("operator");
    let operator = operator.map_or("", |operator| operator.kind());
    let operator = operator.strip_suffix('=').unwrap_or(operator);
    let is_of = |name: &str| {
        parts
            .iter()
            .all(|part| part.kind == TermKind::Builtin(name.to_owned()))
    };
    let both = parts.len() == 2;
    // A side that told nothing leaves no other side to be read as the only one.
    let one = node.kind() == "unary_operator" && parts.len() == 1;
    let term = if both && is_of("str") && operator == "+" {
        terms::builtin("str", at)
    } else if (both && is_of("int") && matches!(operator, "+" | "-" | "*" | "//" | "%"))
        || (one && is_of("int") && matches!(operator, "+" | "-" | "~"))
    {
        terms::builtin("int", at)
    } else if one && is_of("float") && matches!(operator, "+" | "-") {
        terms::builtin("float", at)
    } else {
        terms::unknown(at)
    };
    Value {
        is_operated: !parts.iter().all(terms::is_of_the_language),
        ..Value::of(term)
    }
}

/// A value that is that of one of these, of which what an operator made of one of them stays so.
fn one_of(sides: Vec<Part<'_, Value>>, at: Span) -> Value {
    let is_operated = sides.iter().any(|side| side.gives.is_operated);
    let term = terms::union(terms_of(sides), at);
    Value {
        is_operated,
        ..Value::of(term.unwrap_or_else(|| terms::unknown(at)))
    }
}
