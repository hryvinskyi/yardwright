//! Where the rows of a graph in memory stand, by what they are asked for.

use std::collections::BTreeMap;

use crate::facts::{DeclarationKind, FileFacts, FileModule, LocalId, NamePath};
use crate::names::RelativePath;
use crate::reader::{FileId, ReferenceId, SymbolId};

/// Rows by a name, in the order of their ids.
pub(super) type ByName<T> = BTreeMap<String, Vec<T>>;

/// The rows of a graph by the names, the modules and the paths that lead to them.
#[derive(Debug, Default)]
pub(super) struct Index {
    pub paths: BTreeMap<RelativePath, FileId>,
    pub modules: BTreeMap<FileModule, Vec<FileId>>,
    pub declarations: ByName<SymbolId>,
    /// The blocks of implementations by the types and the contracts that they may be of.
    pub blocks: ByName<SymbolId>,
    pub subtypes: ByName<SymbolId>,
    pub references: ByName<ReferenceId>,
    pub sources: BTreeMap<SymbolId, Vec<ReferenceId>>,
    /// The imports that give something of this name another one, each by its position in its file.
    pub aliases: ByName<(FileId, usize)>,
}

impl Index {
    /// Takes in a file. The files come in the order of their ids.
    pub fn add(&mut self, id: FileId, path: &RelativePath, facts: &FileFacts) {
        self.paths.insert(path.clone(), id);
        let files = self.modules.entry(facts.module.clone()).or_default();
        files.push(id);
        let symbol = |local| SymbolId { file: id, local };
        for declaration in &facts.declarations {
            let own = symbol(declaration.id);
            add_under(&mut self.declarations, &declaration.name, own);
            if declaration.kind == DeclarationKind::Implementation {
                let paths = declaration.target.iter().chain(&declaration.contract);
                for name in paths.flat_map(names_in) {
                    add_under(&mut self.blocks, name, own);
                }
            }
            let above = declaration.supertypes.iter();
            for name in above.flat_map(|supertype| names_in(&supertype.path)) {
                add_under(&mut self.subtypes, name, own);
            }
        }
        for reference in &facts.references {
            let own = ReferenceId {
                file: id,
                local: reference.id,
            };
            add_under(&mut self.references, &reference.name, own);
            if let Some(source) = reference.source.map(symbol) {
                self.sources.entry(source).or_default().push(own);
            }
        }
        for (position, import) in facts.imports.iter().enumerate() {
            let Some(own) = &import.name else {
                continue;
            };
            for name in names_in(&import.path).filter(|name| name != own) {
                add_under(&mut self.aliases, name, (id, position));
            }
        }
    }
}

/// The names of the declarations that a path may lead to.
fn names_in(path: &NamePath) -> impl Iterator<Item = &str> {
    let written = path.candidates.is_empty().then_some(path.written.as_str());
    let named = path.candidates.iter().map(|one| one.name.as_str());
    written.into_iter().chain(named)
}

/// Puts a row under a name once, however often it has the name.
fn add_under<T: PartialEq>(rows: &mut ByName<T>, name: &str, row: T) {
    if let Some(known) = rows.get_mut(name) {
        if known.last() != Some(&row) {
            known.push(row);
        }
    } else {
        rows.insert(name.to_owned(), vec![row]);
    }
}

/// The rows that something leads to.
pub(super) fn under<'i, K: Ord + ?Sized, O: Ord + std::borrow::Borrow<K>, T: Copy>(
    rows: &'i BTreeMap<O, Vec<T>>,
    key: &K,
) -> impl Iterator<Item = T> + 'i {
    rows.get(key).into_iter().flatten().copied()
}

/// Where a fact with this id stands in the list of its file.
pub(super) fn position(id: LocalId) -> Option<usize> {
    usize::try_from(id.0).ok()
}
