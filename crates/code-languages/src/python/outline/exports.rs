//! The list of the names that a module passes on.

use tree_sitter::Node;

use super::super::written::{literal, parts};
use super::Reading;

impl<'t> Reading<'_, 't> {
    /// Takes over the names of a list that is written out, or gives up the list.
    pub(super) fn list_names(&mut self, value: Option<Node<'t>>, adds_to_list: bool) {
        let names = value.and_then(|value| {
            let texts = match value.kind() {
                "list" | "tuple" => parts(value),
                "string" if adds_to_list => vec![value],
                _ => return None,
            };
            texts
                .into_iter()
                .map(|text| literal(text, self.source).map(|(text, _)| text))
                .collect::<Option<Vec<_>>>()
        });
        match names {
            Some(names) if !self.outline.is_computed => {
                let listed = self.outline.listed.get_or_insert_default();
                listed.extend(names);
            }
            _ => {
                self.outline.is_computed = true;
                self.outline.listed = None;
            }
        }
    }
}
