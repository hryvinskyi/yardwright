//! What a method does with its own object: which of its attributes it checks, and where other code may
//! run that gives them other values.

use tree_sitter::Node;

use super::super::written::{is_part_written, only, only_looks};
use super::Reading;
use super::names::Kind;

/// How many attributes of its object are followed through one method.
const MOST_CHECKED: usize = 64;

/// A place at which other code may run.
#[derive(Debug, Clone, Copy)]
pub(in crate::python) struct Run<'t> {
    pub(in crate::python) at: usize,
    /// The function that is called, when the language has one of this name that only looks at what it
    /// is given.
    pub(in crate::python) looks: Option<&'t str>,
}

impl<'t> Reading<'_, 't> {
    /// The method whose object a name stands for here, also in a lambda and in a comprehension of it.
    fn method_of(&self, object: Node<'t>) -> Option<usize> {
        let method = self.open.iter().rev().find(|block| {
            let own = self.outline.blocks.get(block);
            own.is_some_and(|own| !matches!(own.kind, Kind::Lambda | Kind::Comprehension))
        })?;
        let receiver = self.outline.blocks.get(method)?.receiver?;
        (object.kind() == "identifier" && self.text(object) == receiver).then_some(*method)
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

    /// Notes a node at which other code may run: whatever that is, it may have got hold of any object
    /// before.
    pub(super) fn runs(&mut self, node: Node<'t>) {
        let mut looks = None;
        match node.kind() {
            "call" => {
                let function = node.child_by_field_name("function");
                let function = function.map(|function| self.text(function));
                looks = function.filter(|function| only_looks(function));
            }
            "await"
            | "yield"
            | "with_item"
            | "for_statement"
            | "for_in_clause"
            | "import_statement"
            | "import_from_statement"
            | "delete_statement"
            | "class_definition"
            | "decorated_definition"
            // The grammar takes `type(self).name = value` for one.
            | "type_alias_statement" => {}
            "assignment" | "augmented_assignment"
                if node
                    .child_by_field_name("left")
                    .is_some_and(is_part_written) => {}
            _ => return,
        }
        let at = node.start_byte();
        for block in self.open.iter().rev() {
            let Some(own) = self.outline.blocks.get_mut(block) else {
                continue;
            };
            let is_run_here = match own.kind {
                Kind::Module => true,
                // The default values of the parameters are made where the function stands.
                Kind::Function | Kind::Lambda => own.body <= at,
                Kind::Class | Kind::Comprehension => false,
            };
            if is_run_here {
                own.runs.push(Run { at, looks });
                return;
            }
        }
    }
}
