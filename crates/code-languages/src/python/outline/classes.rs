//! What classes and functions are, and what a class holds.

use std::collections::HashSet;

use tree_sitter::Node;

use super::super::written::{only, parts};
use super::Reading;
use super::names::{Kind, What};

/// Where a class first gives one of its attributes a value or a type.
#[derive(Debug, Clone, Copy)]
pub(in crate::python) struct FieldSite<'t> {
    pub(in crate::python) name: &'t str,
    /// The name in the text.
    pub(in crate::python) at: Node<'t>,
    /// The statement that does it.
    pub(in crate::python) statement: Node<'t>,
}

/// What a class holds.
#[derive(Debug, Default)]
pub(in crate::python) struct Shape<'t> {
    pub(in crate::python) methods: HashSet<&'t str>,
    pub(in crate::python) fields: Vec<FieldSite<'t>>,
    known: HashSet<&'t str>,
}

impl<'t> Reading<'_, 't> {
    /// Keeps the first place where a class gives an attribute a value: of the given class, or of the
    /// present block when it is one.
    pub(super) fn field(
        &mut self,
        name: &'t str,
        at: Node<'t>,
        statement: Node<'t>,
        class: Option<usize>,
    ) {
        let class = class.or_else(|| {
            let current = *self.open.last()?;
            (self.current()?.kind == Kind::Class).then_some(current)
        });
        if let Some(shape) = class.and_then(|class| self.outline.classes.get_mut(&class))
            && shape.known.insert(name)
        {
            shape.fields.push(FieldSite {
                name,
                at,
                statement,
            });
        }
    }

    pub(super) fn function(&mut self, node: Node<'t>, above: Option<Node<'t>>) {
        let name = node.child_by_field_name("name");
        let name = name.map_or("", |name| self.text(name));
        let decorators: Vec<&str> = above
            .filter(|above| above.kind() == "decorated_definition")
            .map(|above| parts(above).into_iter())
            .into_iter()
            .flatten()
            .filter(|child| child.kind() == "decorator")
            .filter_map(only)
            .map(|expression| self.text(expression))
            .collect();
        let ends_in = |word: &str| {
            decorators
                .iter()
                .any(|one| one.rsplit('.').next() == Some(word))
        };
        let what = What::Function {
            is_overload: ends_in("overload"),
        };
        self.bind(name, what, node.start_byte());
        *self.outline.definitions.entry(name).or_default() += 1;
        let class = self.open.last().copied().filter(|_| {
            self.current()
                .is_some_and(|block| block.kind == Kind::Class)
        });
        if let Some(shape) = class.and_then(|class| self.outline.classes.get_mut(&class)) {
            shape.methods.insert(name);
        }
        let receiver = class
            .filter(|_| !ends_in("staticmethod"))
            .and_then(|_| first_parameter(node))
            .map(|own| self.text(own));
        self.open_block(node, Kind::Function, name);
        if let Some(block) = self.outline.blocks.get_mut(&node.id()) {
            block.receiver = receiver;
        }
    }

    pub(super) fn class_definition(&mut self, node: Node<'t>) {
        let name = node.child_by_field_name("name");
        let name = name.map_or("", |name| self.text(name));
        self.bind(name, What::Class, node.start_byte());
        *self.outline.definitions.entry(name).or_default() += 1;
        let bases = node.child_by_field_name("superclasses");
        let bases = bases.map(parts).unwrap_or_default();
        let bases = bases.into_iter().filter(|base| base.kind() == "identifier");
        let bases: Vec<&str> = bases.map(|base| self.text(base)).collect();
        self.outline.bases.entry(name).or_default().extend(bases);
        self.outline.classes.insert(node.id(), Shape::default());
        self.open_block(node, Kind::Class, name);
    }
}

/// The name of the first parameter of a function, which names the object of a method.
fn first_parameter(function: Node<'_>) -> Option<Node<'_>> {
    let parameters = function.child_by_field_name("parameters")?;
    let first = only(parameters)?;
    match first.kind() {
        "identifier" => Some(first),
        "typed_parameter" => only(first).filter(|name| name.kind() == "identifier"),
        "default_parameter" | "typed_default_parameter" => first.child_by_field_name("name"),
        _ => None,
    }
}

/// The node of the name of a parameter.
pub(in crate::python) fn parameter_name(parameter: Node<'_>) -> Option<Node<'_>> {
    match parameter.kind() {
        "identifier" => Some(parameter),
        "default_parameter" | "typed_default_parameter" => parameter.child_by_field_name("name"),
        "typed_parameter" => only(parameter).and_then(parameter_name),
        "list_splat_pattern" | "dictionary_splat_pattern" => only(parameter),
        _ => None,
    }
}
