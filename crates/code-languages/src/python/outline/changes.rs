//! Where which name is given a value.

use std::borrow::Cow;

use tree_sitter::Node;

use super::super::written::{literal, parts, removed};
use super::Reading;
use super::classes::FieldSite;
use super::names::{Kind, What};

impl<'t> Reading<'_, 't> {
    /// The names that a statement gives values.
    pub(super) fn targets(&mut self, node: Node<'t>, statement: Node<'t>) {
        let mut waiting = vec![node];
        while let Some(node) = waiting.pop() {
            match node.kind() {
                "identifier" => {
                    let name = self.text(node);
                    self.bind(name, What::Value, node.start_byte());
                    self.field(name, node, statement, None);
                }
                "attribute" => self.attribute_target(node, statement),
                "pattern_list" | "tuple_pattern" | "list_pattern" | "tuple" | "list"
                | "list_splat_pattern" | "as_pattern_target" => {
                    waiting.extend(parts(node).into_iter().rev());
                }
                _ => {}
            }
        }
    }

    /// An attribute that is given a value, of the object of a method or of anything else.
    pub(super) fn attribute_target(&mut self, node: Node<'t>, statement: Node<'t>) {
        let object = node.child_by_field_name("object");
        let attribute = node.child_by_field_name("attribute");
        let (Some(object), Some(attribute)) = (object, attribute) else {
            return;
        };
        if object.kind() != "identifier" {
            return;
        }
        let (owner, name) = (self.text(object), self.text(attribute));
        self.outline.patched.entry(owner).or_default().insert(name);
        let is_own = self.current().and_then(|block| block.receiver) == Some(owner);
        let method = self.current().map_or("", |block| block.name);
        if is_own {
            let place = self.text(node);
            if let Some(block) = self.open.last().copied()
                && let Some(block) = self.outline.blocks.get_mut(&block)
            {
                block
                    .changes
                    .push((node.start_byte(), Cow::Borrowed(place)));
            }
        }
        if is_own && method == "__init__" {
            let class = self.open.iter().rev().nth(1).copied();
            self.field(name, attribute, statement, class);
            if statement.child_by_field_name("right").is_some() {
                let site = FieldSite {
                    name,
                    at: attribute,
                    statement,
                };
                self.given_to_object(site, class);
            }
        } else if let Some(class) = self.class_of_object(owner) {
            let giving = match statement.kind() {
                "assignment" => statement.child_by_field_name("right").map(|_| statement),
                // These give the object nothing that it did not have the name of.
                "augmented_assignment" | "delete_statement" => None,
                // A loop or a `with` gives the attribute that it names.
                _ => Some(node),
            };
            if let Some(statement) = giving {
                let site = FieldSite {
                    name,
                    at: attribute,
                    statement,
                };
                self.given_by_a_method(site, class);
            }
        }
    }

    /// The class of the object that a name stands for here: that of the method around this place
    /// which calls its object so.
    fn class_of_object(&self, name: &str) -> Option<usize> {
        let mut around = self.open.iter().rev().peekable();
        while let Some(block) = around.next() {
            let own = self.outline.blocks.get(block)?;
            if own.receiver == Some(name) {
                return around.peek().map(|class| **class);
            }
            if own.kind == Kind::Class || own.bindings.contains_key(name) {
                return None;
            }
        }
        None
    }

    pub(super) fn assignment(&mut self, node: Node<'t>) {
        let (Some(left), right) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        if left.kind() == "identifier" {
            let name = self.text(left);
            if name == "__all__" && self.is_at_module() {
                self.list_names(right, false);
            }
            if let Some(bound) = right.and_then(|right| self.type_variable(right)) {
                self.outline.type_variables.insert(name, bound);
            }
        }
        self.targets(left, node);
        // `Row = models.Row`: what an annotation states is a type of a value and no other name.
        let names_another = right.is_some_and(|right| {
            matches!(
                right.kind(),
                "identifier" | "attribute" | "subscript" | "binary_operator"
            )
        });
        let written = node.child_by_field_name("type");
        let is_alias = written.is_none_or(|written| self.text(written).ends_with("TypeAlias"));
        if names_another && is_alias && left.kind() == "identifier" {
            self.may_name_type(self.text(left));
        }
    }

    /// The bound of a type variable that a call makes; none for any other value.
    pub(super) fn type_variable(&self, value: Node<'t>) -> Option<Option<Node<'t>>> {
        let function = value.child_by_field_name("function")?;
        if value.kind() != "call" || self.text(function).rsplit('.').next() != Some("TypeVar") {
            return None;
        }
        let arguments = value.child_by_field_name("arguments")?;
        let bound = parts(arguments).into_iter().find(|argument| {
            argument.kind() == "keyword_argument"
                && argument
                    .child_by_field_name("name")
                    .is_some_and(|name| self.text(name) == "bound")
        });
        Some(bound.and_then(|bound| bound.child_by_field_name("value")))
    }

    /// The names and attributes that a `del` statement takes away.
    pub(super) fn removals(&mut self, statement: Node<'t>) {
        for target in removed(statement) {
            if target.kind() == "attribute" {
                self.attribute_target(target, statement);
            } else {
                let name = self.text(target);
                self.bind(name, What::Deleted, target.start_byte());
            }
        }
    }

    /// `setattr` and `delattr` change an attribute of the object of a method as an assignment does.
    pub(super) fn written_by_name(&mut self, call: Node<'t>) {
        let arguments = call.child_by_field_name("arguments");
        let arguments = arguments.map(parts).unwrap_or_default();
        let [object, name, ..] = arguments.as_slice() else {
            return;
        };
        let Some((name, at)) = literal(*name, self.source) else {
            return;
        };
        let object = self.text(*object);
        let function = call.child_by_field_name("function");
        let is_given = function.is_some_and(|function| self.text(function) == "setattr");
        // Only a name that could be written out is one of an attribute that is declared.
        let is_a_name =
            !name.is_empty() && name.chars().all(|one| one.is_alphanumeric() || one == '_');
        if is_given
            && is_a_name
            && let Some(class) = self.class_of_object(object)
        {
            let site = FieldSite {
                name,
                at,
                statement: call,
            };
            self.given_by_a_method(site, class);
        }
        if self.current().and_then(|block| block.receiver) != Some(object) {
            return;
        }
        let place = Cow::Owned(format!("{object}.{name}"));
        if let Some(block) = self.open.last()
            && let Some(block) = self.outline.blocks.get_mut(block)
        {
            block.changes.push((call.start_byte(), place));
        }
    }
}
