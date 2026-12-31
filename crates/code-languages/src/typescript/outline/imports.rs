//! The names that a file takes in from others, and those that it passes on.

use tree_sitter::Node;

use super::names::Learning;
use super::{Imported, Kind, What};
use crate::parts::source::Source;
use crate::typescript::modules::module_named;
use crate::typescript::written::{
    child_of, first_child, has_token, literal, member_name, named_children, names_in, plain,
};

impl<'t> Learning<'t, '_> {
    /// `const x = require('./y')` and `const { x } = require('./y')`.
    pub(super) fn learn_required(
        &mut self,
        node: Node<'t>,
        name: Node<'t>,
        module: Node<'t>,
        hoisted: bool,
    ) {
        let module =
            literal(module, self.source).and_then(|text| module_named(self.directory, text.text));
        let import = |what| {
            let module = module.clone();
            Kind::Import(Imported { module, what })
        };
        if name.kind() == "identifier" {
            let is_awaited = node
                .child_by_field_name("value")
                .is_some_and(|value| value.kind() == "await_expression");
            let what = if is_awaited {
                What::Whole
            } else {
                What::Required
            };
            self.declare(self.source.text(name), import(what), node, hoisted);
            return;
        }
        for (key, own) in taken_names(name) {
            let kind = member_name(key, self.source)
                .map_or(Kind::Hidden, |key| import(What::Named(key.text)));
            self.declare(self.source.text(own), kind, node, hoisted);
        }
    }

    pub(super) fn learn_import(&mut self, node: Node<'t>) {
        let clause = child_of(node, &["import_clause", "import_require_clause"]);
        let Some(clause) = clause else { return };
        let text = [node, clause]
            .iter()
            .find_map(|own| own.child_by_field_name("source"));
        let module = text
            .and_then(|text| literal(text, self.source))
            .and_then(|text| module_named(self.directory, text.text));
        for (_, own, what) in imported(clause, self.source) {
            let module = module.clone();
            let kind = Kind::Import(Imported { module, what });
            self.declare(self.source.text(own), kind, node, false);
        }
    }

    pub(super) fn learn_export(&mut self, node: Node<'t>) {
        if node.child_by_field_name("source").is_some() {
            return;
        }
        if let Some(clause) = child_of(node, &["export_clause"]) {
            for own in named_children(clause) {
                let name = own.child_by_field_name("name");
                let alias = own.child_by_field_name("alias");
                if let (Some(name), None) = (name, alias) {
                    self.passed.insert(self.source.text(name));
                }
            }
        } else if !has_token(node, "default")
            && let Some(block) = self.open.last_mut()
        {
            block.exports = true;
        }
    }
}

/// The names of an import, each as the module calls it and as the file does, with what it takes in.
pub(in crate::typescript) fn imported<'t>(
    clause: Node<'t>,
    source: &Source<'t>,
) -> Vec<(Node<'t>, Node<'t>, What<'t>)> {
    let mut found = Vec::new();
    for child in named_children(clause) {
        match child.kind() {
            "identifier" if clause.kind() == "import_require_clause" => {
                found.push((child, child, What::Required));
            }
            "identifier" => found.push((child, child, What::Named("default"))),
            "namespace_import" => {
                found.extend(first_child(child).map(|own| (own, own, What::Whole)));
            }
            "named_imports" => found.extend(named_children(child).into_iter().filter_map(|own| {
                let name = own.child_by_field_name("name")?;
                let alias = own.child_by_field_name("alias").unwrap_or(name);
                Some((name, alias, What::Named(plain(name, source))))
            })),
            _ => {}
        }
    }
    found
}

/// The names that a pattern takes out of a module, each with its key.
pub(in crate::typescript) fn taken_names(pattern: Node<'_>) -> Vec<(Node<'_>, Node<'_>)> {
    let mut found = Vec::new();
    for child in named_children(pattern) {
        let (key, target) = match child.kind() {
            "pair_pattern" => (
                child.child_by_field_name("key"),
                child.child_by_field_name("value"),
            ),
            "object_assignment_pattern" => {
                let left = child.child_by_field_name("left");
                (left, left)
            }
            _ => (Some(child), Some(child)),
        };
        if let (Some(key), Some(target)) = (key, target) {
            for own in names_in(target) {
                // What is taken out of a part of the module has no name there.
                let is_direct = own == target || target.child_by_field_name("left") == Some(own);
                found.push((if is_direct { key } else { target }, own));
            }
        }
    }
    found
}
