//! What `import` statements tell of a file.

use tree_sitter::Node;
use yw_code_model::facts::{Import, ModuleRef, NameGround, NamePath, ReferenceRole, Target};

use super::super::outline::{Kind, taken};
use super::Reader;
use super::names::nowhere;
use crate::parts::paths::NamePathBuilder;

impl<'t> Reader<'t, '_> {
    /// What an `import` or a `from` statement takes in.
    pub(super) fn import(&mut self, node: Node<'t>) {
        let is_at_module = self.block_kind() == Kind::Module;
        let root = self.blocks.first();
        let root = root.and_then(|root| self.outline.block(*root));
        let listed = self.outline.listed.as_ref();
        for taken in taken(node, self.file, self.source) {
            let is_passed_on = match taken.name {
                Some(name) => listed.is_none_or(|listed| listed.contains(name)),
                // A star passes on what the file does not bind itself.
                None => listed.is_none_or(|listed| {
                    listed
                        .iter()
                        .any(|name| root.is_none_or(|root| !root.bindings.contains_key(name)))
                }),
            };
            let from = taken.imported.from;
            let path = match (&taken.name, from) {
                (Some(_), Some(from)) => taken_path(from, taken.imported.name),
                (None, Some(from)) => whole_path(&from),
                (_, None) => nowhere(taken.imported.name),
            };
            let span = self.source.span(taken.at);
            let Some(site) = self.source.site(span) else {
                continue;
            };
            // Of a name that nothing else could give it is no matter when it is taken in.
            let conditions = if taken.name.is_none() {
                self.standing.conditions()
            } else {
                self.conditions_behind_star(node.start_byte())
            };
            self.facts.import(Import {
                name: taken.name.map(str::to_owned),
                exported: is_at_module && is_passed_on,
                path: path.clone(),
                everything: taken.name.is_none(),
                conditions,
                site,
            });
            if taken.name.is_some() {
                let name = taken.imported.name;
                self.refer(ReferenceRole::Import, name, Target::Path(path), span);
            }
        }
    }
}

fn taken_path(from: ModuleRef, name: &str) -> NamePath {
    NamePathBuilder::new(name)
        .candidate(NameGround::Import, 0, from, name, &[])
        .build()
}

/// The path of a module as one that is taken from the module around it.
fn whole_path(module: &ModuleRef) -> NamePath {
    let taken = |segments: &[String], above: fn(Vec<String>) -> ModuleRef| {
        let split = segments.split_last();
        split.map_or_else(
            || nowhere("*"),
            |(last, rest)| taken_path(above(rest.to_vec()), last),
        )
    };
    match module {
        ModuleRef::Tree(segments) => taken(segments, ModuleRef::Tree),
        ModuleRef::Absolute(segments) => taken(segments, ModuleRef::Absolute),
        ModuleRef::Root(_) | ModuleRef::Named(_) | ModuleRef::Package { .. } => nowhere("*"),
    }
}
