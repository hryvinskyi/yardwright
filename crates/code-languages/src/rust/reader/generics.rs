//! The parameters of generic items.

use std::collections::HashMap;

use tree_sitter::Node;
use yw_code_model::facts::NamePath;

use super::Reader;
use crate::rust::library::{is_marker, name_in};
use crate::rust::outline::Space;
use crate::rust::written::{Written, plain, written};

/// The parameters of one item.
#[derive(Debug, Default)]
pub(super) struct Generics<'t> {
    /// The node of the item.
    of: usize,
    /// The names of the parameters, in their order.
    names: Vec<&'t str>,
    parameters: HashMap<&'t str, Parameter>,
    /// Whether the item also sees the parameters of the one around it, as a method does.
    pub(super) sees_outer: bool,
}

/// What a parameter of an item stands for.
#[derive(Debug, Clone)]
pub(super) enum Parameter {
    /// A type under these traits.
    Type(Vec<NamePath>),
    Constant,
}

impl<'t> Reader<'t, '_> {
    /// Reads the parameters of an item before anything else of it, since the traits that they stand
    /// under may be named behind their use.
    pub(super) fn read_generics(&mut self, node: Node<'t>, sees_outer: bool) {
        self.generics.push(Generics {
            of: node.id(),
            sees_outer,
            ..Generics::default()
        });
        self.later(super::Undo::Generics);
        if let Some(list) = node.child_by_field_name("type_parameters") {
            let mut cursor = list.walk();
            for own in list.named_children(&mut cursor) {
                let name = own.child_by_field_name("name");
                let name = name.and_then(|name| self.source.name(name)).map(plain);
                let parameter = match own.kind() {
                    "type_parameter" => Parameter::Type(self.bounds(own)),
                    "const_parameter" => Parameter::Constant,
                    _ => continue,
                };
                if let (Some(name), Some(generics)) = (name, self.generics.last_mut()) {
                    generics.names.push(name);
                    generics.parameters.insert(name, parameter);
                }
            }
        }
        let mut cursor = node.walk();
        let clause = node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "where_clause");
        let Some(clause) = clause else { return };
        let mut cursor = clause.walk();
        for predicate in clause.named_children(&mut cursor) {
            let left = predicate.child_by_field_name("left");
            let Some(left) = left.filter(|left| left.kind() == "type_identifier") else {
                continue;
            };
            let bounds = self.bounds(predicate);
            let name = plain(self.source.text(left));
            let own = self
                .generics
                .last_mut()
                .and_then(|generics| generics.parameters.get_mut(name));
            if let Some(Parameter::Type(own)) = own {
                own.extend(bounds);
            }
        }
    }

    /// The names of the parameters that a node has itself, in their order. None are told when one
    /// of them is a constant: a number that is given for it is not among the arguments, so that
    /// those behind it would be taken for those of other parameters.
    pub(super) fn own_generics(&self, node: Node<'t>) -> Vec<String> {
        let own = self.generics.last().filter(|own| own.of == node.id());
        let is_constant = |own: &Parameter| matches!(own, Parameter::Constant);
        own.filter(|own| !own.parameters.values().any(is_constant))
            .into_iter()
            .flat_map(|own| &own.names)
            .map(|&name| name.to_owned())
            .collect()
    }

    /// What a name stands for as a parameter of the items around this place.
    pub(super) fn parameter(&self, name: &str) -> Option<&Parameter> {
        for generics in self.generics.iter().rev() {
            if let Some(own) = generics.parameters.get(name) {
                return Some(own);
            }
            if !generics.sees_outer {
                break;
            }
        }
        None
    }

    /// The traits that a parameter is said to stand under.
    fn bounds(&self, node: Node<'t>) -> Vec<NamePath> {
        let Some(list) = node.child_by_field_name("bounds") else {
            return Vec::new();
        };
        let mut cursor = list.walk();
        list.named_children(&mut cursor)
            .filter_map(|bound| Written::of(bound, self.source))
            .map(|path| self.path_of_type(&path))
            .filter(|path| !name_in(path).is_some_and(is_marker))
            .collect()
    }

    /// Where the name of a type leads.
    pub(super) fn path_of_type(&self, path: &Written<'t>) -> NamePath {
        let leads = self.lookup.find(path, Space::Type, self.place());
        let under = self.standing.conditions();
        self.lookup.path(&leads, &written(path), under)
    }
}
