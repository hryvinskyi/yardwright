//! What `import` statements bind.

use tree_sitter::Node;
use yw_code_model::facts::ModuleRef;

use super::{Given, Glob, Imported, Reading, What};
use crate::parts::source::Source;
use crate::python::written::{File, dotted, parts};

/// One name that an import statement binds, or all names of a module.
#[derive(Debug)]
pub(in crate::python) struct Taken<'t> {
    /// The name it has in the file; none for a star import.
    pub(in crate::python) name: Option<&'t str>,
    /// Where the name stands that is taken.
    pub(in crate::python) at: Node<'t>,
    /// Where the name stands that it has in the file.
    pub(in crate::python) bound_at: Node<'t>,
    pub(in crate::python) imported: Imported<'t>,
}

/// The names that an `import` or a `from` statement takes in.
pub(in crate::python) fn taken<'t>(
    node: Node<'t>,
    file: &File,
    source: &Source<'t>,
) -> Vec<Taken<'t>> {
    let mut found = Vec::new();
    let is_from = node.kind() == "import_from_statement";
    let module_name = node.child_by_field_name("module_name");
    let from = module_name.and_then(|module| written_module(module, file, source));
    for child in parts(node) {
        if Some(child) == module_name {
            continue;
        }
        if child.kind() == "wildcard_import" {
            let Some(module) = from.clone() else {
                continue;
            };
            let imported = Imported {
                from: Some(module),
                name: "",
                module: None,
            };
            found.push(Taken {
                name: None,
                at: child,
                bound_at: child,
                imported,
            });
            continue;
        }
        let (written, alias) = match child.kind() {
            "aliased_import" => {
                let written = child.child_by_field_name("name");
                let alias = child.child_by_field_name("alias");
                let Some(written) = written else {
                    continue;
                };
                (written, alias)
            }
            "dotted_name" => (child, None),
            _ => continue,
        };
        let names = dotted(written, source);
        let taken = if is_from {
            let Some(&(name, at)) = names.last() else {
                continue;
            };
            let local = alias.map_or(name, |alias| source.text(alias));
            Taken {
                name: Some(local),
                at,
                bound_at: alias.unwrap_or(at),
                imported: Imported {
                    from: from.clone(),
                    name,
                    module: None,
                },
            }
        } else {
            let taken = whole(&names, alias.map(|alias| (source.text(alias), alias)));
            let Some(taken) = taken else {
                continue;
            };
            taken
        };
        found.push(taken);
    }
    found
}

/// What `import a.b` or `import a.b as x` binds.
fn whole<'t>(
    names: &[(&'t str, Node<'t>)],
    alias: Option<(&'t str, Node<'t>)>,
) -> Option<Taken<'t>> {
    let segments = |names: &[(&str, Node<'_>)]| -> Vec<String> {
        names.iter().map(|(name, _)| (*name).to_owned()).collect()
    };
    let ((local, bound_at), bound) = match alias {
        Some(alias) => (alias, names),
        // Without another name only the first one is bound.
        None => {
            let first = names.get(..1)?;
            (*first.first()?, first)
        }
    };
    let &(name, at) = bound.last()?;
    let above = segments(bound.get(..bound.len().saturating_sub(1))?);
    Some(Taken {
        name: Some(local),
        at,
        bound_at,
        imported: Imported {
            from: Some(ModuleRef::Absolute(above)),
            name,
            module: Some(ModuleRef::Absolute(segments(bound))),
        },
    })
}

/// The module behind `from`; none when the dots lead above the repository.
fn written_module(module: Node<'_>, file: &File, source: &Source<'_>) -> Option<ModuleRef> {
    let names = |node: Node<'_>| -> Vec<String> {
        let names = dotted(node, source).into_iter();
        names.map(|(name, _)| name.to_owned()).collect()
    };
    if module.kind() != "relative_import" {
        return Some(ModuleRef::Absolute(names(module)));
    }
    let mut dots = 0;
    let mut below = Vec::new();
    for child in parts(module) {
        match child.kind() {
            "import_prefix" => dots = source.text(child).matches('.').count(),
            "dotted_name" => below = names(child),
            _ => {}
        }
    }
    let mut path = file.above(dots)?.to_vec();
    path.extend(below);
    Some(ModuleRef::Tree(path))
}

impl<'t> Reading<'_, 't> {
    /// Binds what an import statement takes in.
    pub(super) fn import(&mut self, node: Node<'t>) {
        if node.kind() == "import_statement" {
            for child in parts(node) {
                let written = child.child_by_field_name("name").unwrap_or(child);
                let mut path = String::new();
                for (name, _) in dotted(written, self.source) {
                    if !path.is_empty() {
                        path.push('.');
                    }
                    path.push_str(name);
                    self.outline.submodules.insert(path.clone());
                }
            }
        }
        for taken in taken(node, self.file, self.source) {
            match taken.name {
                Some(name) => {
                    self.bind(name, What::Import(taken.imported), taken.at.start_byte());
                    if self.is_given_to_module(name)
                        && let Some(module) = self.open.first().copied()
                    {
                        let at = taken.bound_at.start_byte();
                        self.gives_anew(module, (name, at), Given::Anything, node);
                    }
                }
                None => {
                    if self.is_at_module()
                        && let Some(module) = taken.imported.from
                    {
                        let at = node.start_byte();
                        let under = self.standing.around();
                        self.outline.globs.push(Glob { at, module, under });
                    }
                }
            }
        }
    }
}
