//! Elements of a page, which are written as `<Name …>`.

use tree_sitter::Node;
use yw_code_model::facts::{ReferenceRole, Target};

use super::names::{imported_from, nowhere, path_of_import, under};
use super::{Reader, Value, terms};
use crate::typescript::outline::{Kind, What};
use crate::typescript::written::{DEFAULT, Holds};

/// The condition under which an element calls its component. The way it is written says so and the
/// language does not: what the element becomes runs it, now or later or not at all.
const ELEMENT: &str = "JSX";

/// How many names a component may be named by.
const MOST_NAMES: usize = 16;

impl<'t> Reader<'t, '_> {
    /// States the component that an element names.
    pub(super) fn call_component(&mut self, element: Node<'t>) {
        let Some(name) = element.child_by_field_name("name") else {
            return;
        };
        match name.kind() {
            "identifier" => self.call_named(name),
            "member_expression" => self.call_member(name),
            _ => {}
        }
    }

    fn call_named(&mut self, node: Node<'t>) {
        let (name, at) = (self.source.text(node), self.source.span(node));
        if name.starts_with(|letter: char| letter.is_lowercase()) {
            // An element of the page itself.
            return;
        }
        let known = self.lookup(name, false);
        let Some((id, own)) = known.and_then(|id| Some((id, self.outline.binding(id)?))) else {
            let target = Target::Path(nowhere(name));
            self.refer(ReferenceRole::Call, name, target, at);
            return;
        };
        if !own.is_lasting() {
            self.read_name(name, at, ReferenceRole::Call, false);
            return;
        }
        let mut path = match &own.kind {
            Kind::Variable if own.is_item => {
                if !matches!(own.holds(self.source), Some(Holds::Function | Holds::Class)) {
                    let target = Target::Path(self.path(id));
                    self.refer(ReferenceRole::Value, name, target, at);
                    return;
                }
                self.path(id)
            }
            Kind::Function | Kind::Class => self.path_told(id, at),
            Kind::Import(import) => match import.what {
                What::Named(_) => path_of_import(import, name),
                What::Whole | What::Required => {
                    imported_from(import.module.as_ref(), DEFAULT, name)
                }
            },
            Kind::Hidden if self.renamed.contains_key(&id) => self.path(id),
            Kind::Variable
            | Kind::Interface
            | Kind::Alias
            | Kind::Enum
            | Kind::Namespace(_)
            | Kind::Parameter(_)
            | Kind::Said
            | Kind::Hidden => return,
        };
        under(&mut path, Some(ELEMENT));
        self.refer(ReferenceRole::Call, name, Target::Path(path), at);
    }

    /// `<ui.Button>`, and with more names before the last one.
    fn call_member(&mut self, node: Node<'t>) {
        let mut names = Vec::new();
        let mut first = node;
        while first.kind() == "member_expression" && names.len() < MOST_NAMES {
            let (Some(object), Some(name)) = (
                first.child_by_field_name("object"),
                first.child_by_field_name("property"),
            ) else {
                return;
            };
            names.push(name);
            first = object;
        }
        let at = self.source.span(first);
        let mut value = match first.kind() {
            "identifier" => {
                let name = self.source.text(first);
                self.read_name(name, at, ReferenceRole::Value, true)
            }
            "this" => Value::of(self.receiver(at), at),
            _ => return,
        };
        while let Some(own) = names.pop() {
            let (name, at) = (self.source.text(own), self.source.span(own));
            let (role, condition) = if names.is_empty() {
                (ReferenceRole::Call, Some(ELEMENT))
            } else {
                (ReferenceRole::Value, None)
            };
            let within = value.within.as_ref();
            if let Some(within) = within.filter(|within| self.is_within(within, false, name)) {
                value = self.read_from(within, name, (at, at), role, condition);
                continue;
            }
            let receiver = if condition.is_some() {
                terms::assumed(value.term)
            } else {
                value.term
            };
            let target = Target::Member {
                receiver: receiver.clone(),
                name: name.to_owned(),
            };
            self.refer(role, name, target, at);
            value = Value::of(terms::member(receiver, name, at), at);
        }
    }
}
