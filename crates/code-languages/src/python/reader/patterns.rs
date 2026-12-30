//! What the patterns of `with`, of `except` and of `case` take in.

use tree_sitter::Node;
use yw_code_model::facts::{ReferenceRole, Target};
use yw_code_model::terms::Term;

use super::super::terms;
use super::super::written::{only, parts};
use super::Reader;
use super::annotations::Depth;
use super::values::Value;
use crate::parts::walk::Open;

impl<'t> Reader<'t, '_> {
    /// `value as name`, of `with` and of `except`.
    pub(super) fn as_pattern(
        &mut self,
        left: Open<'t, Value>,
        above: Option<&Open<'t, Value>>,
    ) -> Value {
        let node = left.node;
        let at = self.source.span(node);
        let value = left.parts.into_iter().next().map(|part| part.gives);
        let value = value.unwrap_or_else(|| Value::unknown(at));
        let around = above.map_or("", |above| above.node.kind());
        let term = match around {
            "with_item" if self.is_async_with => {
                let entered = terms::result_of_member(value.term.clone(), "__aenter__", at);
                terms::awaited(&entered, at)
            }
            "with_item" => terms::result_of_member(value.term.clone(), "__enter__", at),
            "except_clause" => {
                only(node).map_or_else(|| terms::unknown(at), |written| self.raised(written))
            }
            _ => return value,
        };
        if let Some(alias) = node.child_by_field_name("alias") {
            self.bind_pattern(alias, &Value::of(term), 0);
        }
        value
    }

    /// What `except` catches: an instance of one of the classes that are named.
    pub(super) fn raised(&mut self, written: Node<'t>) -> Term {
        let at = self.source.span(written);
        if written.kind() != "tuple" {
            return self.annotation(written, Depth::UNTOLD);
        }
        let classes: Vec<Term> = parts(written)
            .into_iter()
            .map(|class| self.annotation(class, Depth::UNTOLD))
            .collect();
        terms::union(classes, at).unwrap_or_else(|| terms::unknown(at))
    }

    /// The pattern of a `case`: the classes and values that it names are used, and the names that
    /// it takes the value in are given one.
    pub(super) fn pattern(&mut self, pattern: Node<'t>) {
        let mut waiting = vec![(pattern, false)];
        while let Some((node, is_head)) = waiting.pop() {
            let at = self.source.span(node);
            match node.kind() {
                "dotted_name" => match parts(node).as_slice() {
                    [name] if !is_head => self.bind_name(*name, Some(terms::unknown(at)), None),
                    names => self.read_dotted(names),
                },
                "identifier" => {}
                "keyword_pattern" => {
                    let values = parts(node).into_iter().skip(1);
                    waiting.extend(values.map(|value| (value, false)));
                }
                "as_pattern" | "splat_pattern" => {
                    for child in parts(node) {
                        if child.kind() == "identifier" {
                            self.bind_name(child, Some(terms::unknown(at)), None);
                        } else {
                            waiting.push((child, false));
                        }
                    }
                }
                _ => {
                    let is_class = node.kind() == "class_pattern";
                    for (position, child) in parts(node).into_iter().enumerate() {
                        waiting.push((child, is_class && position == 0));
                    }
                }
            }
        }
    }

    pub(super) fn read_dotted(&mut self, names: &[Node<'t>]) {
        let mut value: Option<Value> = None;
        for node in names {
            let name = self.source.text(*node);
            let at = self.source.span(*node);
            value = Some(match value {
                None => self.read_name(name, at, node.start_byte(), ReferenceRole::Value),
                Some(owner) => {
                    let target = Target::Member {
                        receiver: owner.term.clone(),
                        name: name.to_owned(),
                    };
                    self.refer(ReferenceRole::Value, name, target, at);
                    Value::of(terms::member(owner.term, name, at))
                }
            });
        }
    }
}
