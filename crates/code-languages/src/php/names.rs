//! What names mean: namespaces, imports, and what the file declares itself.

use std::collections::{HashMap, HashSet};

use yw_code_model::facts::{ModuleRef, NameGround, NamePath};

use crate::parts::paths::NamePathBuilder;

/// The three kinds of names, which are imported and declared apart from each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum NameKind {
    /// A class, an interface, a trait or an enumeration.
    Class,
    Function,
    Constant,
}

/// A name with the namespaces written before it.
#[derive(Debug, Clone)]
pub(super) struct Written<'t> {
    text: &'t str,
    start: Start,
    segments: Vec<&'t str>,
}

/// From where a name is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    /// From the imports and the present namespace.
    Here,
    /// From the present namespace alone, as behind `namespace\`.
    Namespace,
    /// From the namespace that holds all others.
    Top,
}

/// A part of a file in one namespace.
#[derive(Debug, Default)]
pub(super) struct Space<'t> {
    pub(super) path: Vec<&'t str>,
    imports: HashMap<(NameKind, &'t str), Vec<&'t str>>,
}

/// What the text declares, by its namespace.
#[derive(Debug, Default)]
pub(super) struct Declared<'t>(HashMap<Vec<&'t str>, HashSet<(NameKind, &'t str)>>);

impl<'t> Written<'t> {
    pub(super) fn of(text: &'t str) -> Self {
        let mut segments: Vec<&str> = text.split('\\').filter(|part| !part.is_empty()).collect();
        let start = if text.starts_with('\\') {
            Start::Top
        } else if segments.len() > 1 && segments[0].eq_ignore_ascii_case("namespace") {
            segments.remove(0);
            Start::Namespace
        } else {
            Start::Here
        };
        Self {
            text,
            start,
            segments,
        }
    }

    /// The same name looked for from the namespace that holds all others, as one in a text is.
    pub(super) fn from_top(text: &'t str) -> Self {
        Self {
            start: Start::Top,
            ..Self::of(text)
        }
    }

    /// The name without its namespaces.
    pub(super) fn name(&self) -> &'t str {
        self.segments.last().copied().unwrap_or(self.text)
    }
}

impl<'t> Space<'t> {
    pub(super) fn of(path: Vec<&'t str>) -> Self {
        Self {
            path,
            imports: HashMap::new(),
        }
    }

    pub(super) fn import(&mut self, kind: NameKind, name: &'t str, path: Vec<&'t str>) {
        self.imports.insert((kind, name), path);
    }

    /// Where a name leads that stands in this namespace.
    pub(super) fn leads(
        &self,
        written: &Written<'_>,
        kind: NameKind,
        declared: &Declared<'t>,
    ) -> NamePath {
        let paths = NamePathBuilder::new(written.text);
        let Some((name, before)) = written.segments.split_last() else {
            return paths.build();
        };
        let imported = |paths: NamePathBuilder, module: &[&str], name: &str| {
            paths.candidate(NameGround::Import, 0, named(module), name, &[])
        };
        match (written.start, before.first()) {
            (Start::Top, _) => imported(paths, before, name),
            (Start::Here, Some(first)) => {
                // What stands first may be an import, whatever it is the beginning of.
                let own = self.imports.get(&(NameKind::Class, *first));
                let start = own.map_or_else(
                    || [self.path.as_slice(), &[*first]].concat(),
                    |own| own.iter().map(|part| &**part).collect(),
                );
                let rest = before.get(1..).unwrap_or_default();
                imported(paths, &[start.as_slice(), rest].concat(), name)
            }
            (Start::Namespace, Some(_)) => {
                imported(paths, &[self.path.as_slice(), before].concat(), name)
            }
            (Start::Namespace, None) => self.beside(paths, kind, name, declared),
            (Start::Here, None) => {
                if let Some((own, module)) = self
                    .imports
                    .get(&(kind, *name))
                    .and_then(|path| path.split_last())
                {
                    return imported(paths, module, own).build();
                }
                let paths = self.beside(paths, kind, name, declared);
                // Only a function and a constant are looked for among those of no namespace too.
                if kind == NameKind::Class || self.path.is_empty() {
                    paths
                } else {
                    paths.candidate(NameGround::Ambient, 1, named(&[]), name, &[])
                }
            }
        }
        .build()
    }

    /// A name of this namespace itself.
    fn beside(
        &self,
        paths: NamePathBuilder,
        kind: NameKind,
        name: &str,
        declared: &Declared<'t>,
    ) -> NamePathBuilder {
        let ground = if declared.has(&self.path, kind, name) {
            NameGround::SameFile
        } else {
            NameGround::SameModule
        };
        paths.candidate(ground, 0, named(&self.path), name, &[])
    }
}

impl<'t> Declared<'t> {
    pub(super) fn add(&mut self, space: &[&'t str], kind: NameKind, name: &'t str) {
        let own = self.0.entry(space.to_vec()).or_default();
        own.insert((kind, name));
    }

    fn has(&self, space: &[&'t str], kind: NameKind, name: &str) -> bool {
        let own = self.0.get(space);
        own.is_some_and(|own| own.contains(&(kind, name)))
    }
}

/// A type that is declared in a namespace of this file, by a name that the text cannot write.
pub(super) fn own_type(space: &Space<'_>, name: &str) -> NamePath {
    NamePathBuilder::new(name)
        .candidate(NameGround::SameFile, 0, named(&space.path), name, &[])
        .build()
}

fn named(path: &[&str]) -> ModuleRef {
    ModuleRef::Named(path.iter().map(|&part| part.to_owned()).collect())
}
