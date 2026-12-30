//! What a method does with its own object: which of its attributes it checks, and where something
//! else may give them other values.

use tree_sitter::Node;

use super::super::written::{literal, only, parts};
use super::Reading;
use super::names::Kind;

/// How many attributes of its object are followed through one method.
const MOST_CHECKED: usize = 64;

/// The functions of the language that change no attribute of what they are given.
const LOOKING: [&str; 16] = [
    "isinstance",
    "issubclass",
    "hasattr",
    "getattr",
    "callable",
    "type",
    "id",
    "len",
    "repr",
    "str",
    "bool",
    "hash",
    "print",
    "format",
    "dir",
    "super",
];

impl<'t> Reading<'_, 't> {
    /// The method whose object a name stands for here, also in a lambda and in a comprehension of it.
    fn method_of(&self, object: Node<'t>) -> Option<usize> {
        let around = self.open.iter().rev().find(|block| {
            let own = self.outline.blocks.get(block);
            own.is_some_and(|own| !matches!(own.kind, Kind::Lambda | Kind::Comprehension))
        });
        let method = *around?;
        let receiver = self.outline.blocks.get(&method)?.receiver?;
        let is_it = object.kind() == "identifier" && self.text(object) == receiver;
        is_it.then_some(method)
    }

    /// Keeps the first place where a method checks an attribute of its object.
    pub(super) fn checked(&mut self, node: Node<'t>) {
        if node.kind() != "attribute" {
            return;
        }
        let object = node.child_by_field_name("object");
        let Some(method) = object.and_then(|object| self.method_of(object)) else {
            return;
        };
        let place = self.text(node);
        if let Some(method) = self.outline.blocks.get_mut(&method)
            && method.checked.len() < MOST_CHECKED
            && !method.checked.iter().any(|(known, _)| *known == place)
        {
            method.checked.push((place, node));
        }
    }

    /// `isinstance(self.name, C)` checks the attribute.
    pub(super) fn checked_by_call(&mut self, call: Node<'t>, function: &str) {
        if function == "isinstance"
            && let Some(subject) = call.child_by_field_name("arguments").and_then(only)
        {
            self.checked(subject);
        }
    }

    /// Notes a call by which the object of the present method may get other attributes: one of its own
    /// methods, or anything that is given the object.
    pub(super) fn handed(&mut self, call: Node<'t>) {
        if !self.may_change_object(call) {
            return;
        }
        // It changes nothing outside a lambda, which runs at another time.
        let block = self.open.iter().rev().find(|block| {
            let own = self.outline.blocks.get(block);
            own.is_some_and(|own| own.kind != Kind::Comprehension)
        });
        if let Some(block) = block.copied()
            && let Some(block) = self.outline.blocks.get_mut(&block)
        {
            block.handed.push(call.start_byte());
        }
    }

    fn may_change_object(&self, call: Node<'t>) -> bool {
        let is_object = |node: Node<'t>| self.method_of(node).is_some();
        let Some(function) = call.child_by_field_name("function") else {
            return false;
        };
        let written = call.child_by_field_name("arguments");
        let written = written.map(parts).unwrap_or_default();
        let is_on_it = match function.kind() {
            "attribute" => function.child_by_field_name("object").is_some_and(|of| {
                let above = of.child_by_field_name("function");
                is_object(of) || above.is_some_and(|above| self.text(above) == "super")
            }),
            "identifier" => is_object(function),
            _ => false,
        };
        if is_on_it {
            return true;
        }
        let name = self.text(function);
        if LOOKING.contains(&name) {
            return false;
        }
        // What these write by a name that the text gives is told as an assignment.
        if matches!(name, "setattr" | "delattr")
            && written
                .get(1)
                .is_some_and(|name| literal(*name, self.source).is_some())
        {
            return false;
        }
        let mut waiting = written;
        while let Some(given) = waiting.pop() {
            match given.kind() {
                "identifier" if is_object(given) => return true,
                "keyword_argument" => waiting.extend(given.child_by_field_name("value")),
                "parenthesized_expression"
                | "tuple"
                | "list"
                | "set"
                | "dictionary"
                | "pair"
                | "list_splat"
                | "dictionary_splat"
                | "conditional_expression"
                | "boolean_operator" => waiting.extend(parts(given)),
                _ => {}
            }
        }
        false
    }
}
