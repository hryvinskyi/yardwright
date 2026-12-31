//! What gives names their values.

use tree_sitter::Node;
use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::super::outline::Kind;
use super::super::terms;
use super::super::written::{only, parts, removed};
use super::Reader;
use super::annotations::Depth;
use super::values::{Value, operated};
use crate::parts::walk::Open;

/// How many patterns that lie inside each other are taken apart.
const DEEPEST_PATTERN: usize = 8;

pub(super) fn is_pattern(kind: &str) -> bool {
    matches!(
        kind,
        "pattern_list" | "tuple_pattern" | "list_pattern" | "tuple" | "list"
    )
}

impl<'t> Reader<'t, '_> {
    /// Says which nodes are given a value and are not read.
    pub(super) fn mark(&mut self, node: Option<Node<'t>>) {
        let mut waiting: Vec<Node<'t>> = node.into_iter().collect();
        while let Some(node) = waiting.pop() {
            match node.kind() {
                "identifier" | "attribute" => {
                    self.targets.insert(node.id());
                }
                "list_splat_pattern" | "as_pattern_target" => waiting.extend(parts(node)),
                kind if is_pattern(kind) => waiting.extend(parts(node)),
                _ => {}
            }
        }
    }

    pub(super) fn assign(&mut self, left: Open<'t, Value>) -> Value {
        let node = left.node;
        let at = self.source.span(node);
        let value = left.gave("right").cloned();
        let written = node.child_by_field_name("type");
        let annotation = written
            .filter(|_| !self.aliases.contains(&node.id()))
            .map(|written| self.annotation(written, Depth::TOLD));
        // What is told of nothing is given all the same.
        let has_value = node.child_by_field_name("right").is_some();
        let value = value.unwrap_or_else(|| Value::unknown(at));
        if let Some(target) = node.child_by_field_name("left") {
            match target.kind() {
                "identifier" if has_value && annotation.is_none() => self.give(target, &value),
                "identifier" => {
                    let given = has_value.then(|| value.term.clone());
                    self.bind_name(target, given, annotation);
                }
                "attribute" => {
                    let given = has_value.then(|| value.term.clone());
                    self.write_attribute(target, given, annotation, value.is_annotated);
                }
                "subscript" => self.forget_checks(),
                kind if is_pattern(kind) => self.bind_pattern(target, &value, 0),
                _ => {}
            }
        }
        value
    }

    /// Gives the parts of a pattern those of a value.
    pub(super) fn bind_pattern(&mut self, node: Node<'t>, value: &Value, depth: usize) {
        let at = self.source.span(node);
        match node.kind() {
            "identifier" => self.give(node, value),
            "attribute" => self.write_attribute(node, Some(value.term.clone()), None, false),
            "subscript" => self.forget_checks(),
            "as_pattern_target" => {
                for inner in parts(node) {
                    self.bind_pattern(inner, value, depth);
                }
            }
            // The value is what any of those may be that the star takes.
            "list_splat_pattern" => {
                let rest = terms::nameless("list", vec![value.term.clone()], at);
                if let Some(inner) = only(node) {
                    self.bind_name(inner, Some(rest), None);
                }
            }
            kind if is_pattern(kind) && depth < DEEPEST_PATTERN => {
                let children = parts(node);
                // How many values a star takes is not told, nor where those behind it stand.
                let is_starred = children
                    .iter()
                    .any(|child| child.kind() == "list_splat_pattern");
                let is_paired = !is_starred && value.items.len() == children.len();
                for (position, child) in children.into_iter().enumerate() {
                    let item = value.items.get(position).filter(|_| is_paired).cloned();
                    let item = item.unwrap_or_else(|| {
                        Value::of(if is_starred {
                            terms::element(&value.term, at)
                        } else {
                            terms::place(&value.term, position, at)
                        })
                    });
                    self.bind_pattern(child, &item, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// Gives a name the value of an expression. What an operator made of something that is not of
    /// the language is told by nothing that was stated of the name before.
    fn give(&mut self, name: Node<'t>, value: &Value) {
        if value.is_operated && self.is_in_code() {
            self.set_local(name, value.term.clone());
        } else {
            self.bind_name(name, Some(value.term.clone()), None);
        }
    }

    /// Gives a name a value, or states its type.
    pub(super) fn bind_name(
        &mut self,
        node: Node<'t>,
        value: Option<Term>,
        annotation: Option<Term>,
    ) {
        let name = self.source.text(node);
        let at = self.source.span(node);
        if let Some(value) = &value {
            self.note_instead(node, value);
        }
        match self.block_kind() {
            Kind::Module => self.settle_variable(name, value, annotation),
            Kind::Class => {
                if let Some(class) = self.classes.last_mut() {
                    let types = class.types.entry(name).or_default();
                    types.annotated = annotation.or_else(|| types.annotated.take());
                    if let Some(value) = value {
                        types.write(value, false);
                    }
                }
            }
            Kind::Function | Kind::Lambda | Kind::Comprehension => {
                if !self.is_global_here(name) {
                    let term = self.local_term(name, value, annotation, at);
                    self.set_local(node, term);
                }
            }
        }
    }

    fn is_in_code(&self) -> bool {
        matches!(
            self.block_kind(),
            Kind::Function | Kind::Lambda | Kind::Comprehension
        )
    }

    fn is_global_here(&self, name: &str) -> bool {
        let block = self.blocks.last();
        let block = block.and_then(|block| self.outline.block(*block));
        block.is_some_and(|block| block.globals.contains(name))
    }

    /// Gives a variable of a function what it holds from here on.
    fn set_local(&mut self, node: Node<'t>, term: Term) {
        let name = self.source.text(node);
        if !self.is_global_here(name) {
            self.scopes.assign(name, term.clone());
            self.local(name, self.source.span(node), term);
        }
    }

    /// `target += value` and its like: what `target = target + value` gives.
    pub(super) fn augment(&mut self, left: Open<'t, Value>) {
        let node = left.node;
        let at = self.source.span(node);
        let parts = left.parts.into_iter().map(|part| part.gives.term);
        let parts: Vec<Term> = parts.collect();
        let Some(target) = node.child_by_field_name("left") else {
            return;
        };
        match target.kind() {
            "identifier" => self.give(target, &operated(node, &parts, at)),
            "attribute" => {
                self.forget_checks();
                self.augment_member(node, target, parts);
            }
            "subscript" => self.forget_checks(),
            _ => {}
        }
    }

    /// The attributes that a `del` names are written, not read.
    pub(super) fn mark_removed(&mut self, statement: Node<'t>) {
        for target in removed(statement) {
            if target.kind() == "attribute" {
                self.mark(Some(target));
            }
        }
    }

    /// `del`, behind which a name or an attribute holds nothing that is known.
    pub(super) fn remove(&mut self, statement: Node<'t>) {
        self.forget_checks();
        for target in removed(statement) {
            match target.kind() {
                "identifier" => self.unset(target),
                "attribute" => self.write_attribute(target, None, None, false),
                _ => {}
            }
        }
    }

    /// What a `del` takes from a name of a module is told by all that the file does with it.
    fn unset(&mut self, node: Node<'t>) {
        let name = self.source.text(node);
        let unknown = terms::unknown(self.source.span(node));
        match self.block_kind() {
            Kind::Module => {}
            Kind::Class => {
                if let Some(class) = self.classes.last_mut() {
                    class.types.entry(name).or_default().write(unknown, false);
                }
            }
            Kind::Function | Kind::Lambda | Kind::Comprehension => {
                if !self.is_global_here(name) && self.scopes.knows(name) {
                    self.scopes.assign(name, unknown);
                }
            }
        }
    }

    /// What a variable of a function is behind an assignment: what its annotation states, and what
    /// it is given where nothing is stated or what is given is known.
    fn local_term(
        &mut self,
        name: &'t str,
        value: Option<Term>,
        annotation: Option<Term>,
        at: Span,
    ) -> Term {
        let Some(frame) = self.frames.last_mut() else {
            return annotation.or(value).unwrap_or_else(|| terms::unknown(at));
        };
        if let Some(annotation) = annotation {
            frame.annotations.insert(name, annotation.clone());
            return annotation;
        }
        let value = value.unwrap_or_else(|| terms::unknown(at));
        let stated = frame.annotations.get(name);
        stated
            .filter(|_| terms::is_unknown(&value))
            .cloned()
            .unwrap_or(value)
    }

    /// `x := value`.
    pub(super) fn walrus(&mut self, left: Open<'t, Value>) -> Value {
        let node = left.node;
        let at = self.source.span(node);
        let value = left.gave("value").cloned();
        let value = value.unwrap_or_else(|| Value::unknown(at));
        if let Some(name) = node.child_by_field_name("name") {
            self.give(name, &value);
        }
        value
    }
}
