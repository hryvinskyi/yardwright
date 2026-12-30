//! What a method does with its own object: which of its attributes it checks, and where something
//! else may give them other values.

use tree_sitter::Node;

use super::super::written::{literal, only};
use super::Reading;
use super::carried::{Carried, given_to};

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
        let (method, own) = self.present_method()?;
        self.is_named(object, own).then_some(method)
    }

    fn is_named(&self, node: Node<'t>, name: &str) -> bool {
        node.kind() == "identifier" && self.text(node) == name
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
    /// methods, code of the method that names the object, or anything that is given one of these or
    /// the object.
    pub(super) fn handed(&mut self, call: Node<'t>) {
        if let Some((_, object)) = self.present_method() {
            let what = self.handed_by(call, object);
            self.hands(call.start_byte(), what);
        }
    }

    /// A function of a method that is decorated is handed to what decorates it.
    pub(super) fn handed_to_decorators(&mut self, definition: Node<'t>) {
        if let Some(own) = definition.child_by_field_name("definition") {
            self.hands(definition.start_byte(), vec![Carried::Code(own.id())]);
        }
    }

    fn handed_by(&self, call: Node<'t>, object: &str) -> Vec<Carried<'t>> {
        let Some(function) = call.child_by_field_name("function") else {
            return Vec::new();
        };
        let run = match function.kind() {
            "attribute" => {
                let of = function.child_by_field_name("object");
                let above = of.and_then(|of| of.child_by_field_name("function"));
                if of.is_some_and(|of| self.is_named(of, object))
                    || above.is_some_and(|above| self.text(above) == "super")
                {
                    return vec![Carried::Object];
                }
                // What a name holds is run by its methods as well: `later.start()`.
                of.filter(|of| of.kind() == "identifier")
            }
            "identifier" if LOOKING.contains(&self.text(function)) => return Vec::new(),
            _ => Some(function),
        };
        let written = given_to(call);
        // What these write by a name that the text gives is told as an assignment.
        if matches!(self.text(function), "setattr" | "delattr")
            && written
                .get(1)
                .is_some_and(|name| literal(*name, self.source).is_some())
        {
            return Vec::new();
        }
        self.carried(written.into_iter().chain(run).collect(), object, false)
    }
}
