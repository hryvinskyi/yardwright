//! What `import` statements tell of a file.

use tree_sitter::Node;
use yw_code_model::facts::{Import, ModuleRef, NameGround, NamePath, ReferenceRole, Target};
use yw_code_model::terms::{Term, TermKind};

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
                Some(name) => self.is_listed(name),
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
            // Beside it stands what a function gives the module this way.
            if let Some(instead) = self.instead.get_mut(&taken.bound_at.start_byte()) {
                *instead = Some(path.clone());
            }
            if taken.name.is_some() {
                let name = taken.imported.name;
                self.refer(ReferenceRole::Import, name, Target::Path(path), span);
            }
        }
    }
}

impl<'t> Reader<'t, '_> {
    /// Whether a star import elsewhere brings a name of this module. Without a list of its names those
    /// that begin with an underscore stay here.
    fn is_listed(&self, name: &str) -> bool {
        let listed = self.outline.listed.as_ref();
        listed.map_or_else(|| !name.starts_with('_'), |listed| listed.contains(name))
    }

    /// Learns where the module gives something else to a name that it takes in.
    pub(super) fn find_instead(&mut self) {
        let given = self.blocks.first().map(|root| {
            let given = self.outline.given_instead(*root);
            given.into_iter().map(|one| (one.at, None)).collect()
        });
        self.instead = given.unwrap_or_default();
    }

    /// Keeps where the value leads that such a name is given.
    pub(super) fn note_instead(&mut self, name: Node<'t>, value: &Term) {
        if let Some(path) = self.instead.get_mut(&name.start_byte())
            && let TermKind::ValueOf(of) = &value.kind
        {
            *path = Some(of.clone());
        }
    }

    /// Tells what the module gives the names that it takes in, beside what they were taken from:
    /// whoever asks the module for one gets whichever of the two is there by then. A name that the
    /// module declares as a variable too says so itself.
    pub(super) fn tell_instead(&mut self) {
        let Some(root) = self.blocks.first().copied() else {
            return;
        };
        for one in self.outline.given_instead(root) {
            let end = one.at.saturating_add(one.name.len());
            let site = self.source.site(self.source.between(one.at, end));
            let Some(site) = site.filter(|_| !self.variables.contains_key(one.name)) else {
                continue;
            };
            let path = self.instead.remove(&one.at).flatten();
            self.facts.import(Import {
                name: Some(one.name.to_owned()),
                exported: self.is_listed(one.name),
                path: path.unwrap_or_else(|| nowhere(one.name)),
                everything: false,
                conditions: one.conditions.clone(),
                site,
            });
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
