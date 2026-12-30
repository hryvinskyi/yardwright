//! Where the code of a package stands, and by which names it is imported.

use std::collections::HashSet;
use std::ops::Range;

use yw_code_model::gaps::Gap;
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::SourceRoot;

use super::Repository;
use super::config::Names;
use super::modules::{all_in, is_code};
use crate::manifests::json::{Entry, Json};
use crate::manifests::manifest::Manifest;
use crate::manifests::paths::child;
use crate::typescript::module_of;

/// The entries that name the file by which a package is imported, the first one first.
const ENTRIES: [&str; 3] = ["main", "module", "types"];

/// Directories that a build writes.
const BUILT: [&str; 4] = ["dist", "lib", "build", "out"];

/// The directory that code usually stands in from which a build writes such a directory.
const SOURCE: &str = "src";

/// The roots of the package in a directory. Those by which it is imported stand first, the one of
/// its entry before the others.
pub(super) fn roots(
    repository: &Repository<'_>,
    directory: &Directory,
    manifest: &Manifest<'_>,
    gaps: &mut Vec<Gap>,
) -> Vec<SourceRoot> {
    let names = repository
        .configs
        .names(&repository.modules, directory, gaps);
    let mut found: Vec<(Vec<String>, Directory)> = Vec::new();
    if let Some(name) = manifest.name() {
        let own: Vec<String> = name.split('/').map(str::to_owned).collect();
        let reading = Reading {
            repository,
            directory,
            names: &names,
        };
        for entry in reading.entries(manifest) {
            match entry {
                Ok((inside, there)) => {
                    found.push((own.iter().cloned().chain(inside).collect(), there));
                }
                Err((path, at)) => gaps.push(manifest.missing(path, at)),
            }
        }
        found.push((own, directory.clone()));
    }
    found.extend(names.roots);
    let mut seen = HashSet::new();
    found.retain(|root| seen.insert(root.clone()));
    let roots = found.into_iter().map(|(prefix, directory)| SourceRoot {
        directory,
        prefix,
        each_file_alone: false,
        test: false,
    });
    roots.collect()
}

/// A name inside a package with the module or the directory that it stands for, or a path that leads
/// to none.
type Settled<'m> = Result<(Vec<String>, Directory), (&'m str, Range<usize>)>;

struct Reading<'r> {
    repository: &'r Repository<'r>,
    directory: &'r Directory,
    names: &'r Names,
}

impl Reading<'_> {
    fn entries<'m>(&self, manifest: &'m Manifest<'_>) -> Vec<Settled<'m>> {
        let root = manifest.root();
        let Some(exports) = root.get("exports") else {
            let named = ENTRIES.iter().filter_map(|entry| root.get(entry));
            let named = named.flat_map(Json::texts).collect();
            return self.first(Vec::new(), named).into_iter().collect();
        };
        let is_by_name = |own: &&Entry<'_>| own.key().starts_with('.');
        let mut by_name = exports.entries().iter().filter(is_by_name).peekable();
        if by_name.peek().is_none() {
            return self
                .first(Vec::new(), targets(exports))
                .into_iter()
                .collect();
        }
        let mut itself = Vec::new();
        let mut inside = Vec::new();
        for entry in by_name {
            let targets = targets(&entry.value);
            let name = entry.key().trim_start_matches('.').trim_start_matches('/');
            let own = if name.contains('*') {
                all_in(name).and_then(|above| self.first_of_all(segments(above), targets))
            } else {
                self.first(module_in(name), targets)
            };
            // The name of the package itself leads to one module, whatever else it offers.
            match own {
                Some(own) if name.is_empty() => itself.push(own),
                Some(own) => inside.push(own),
                None => {}
            }
        }
        itself.append(&mut inside);
        itself
    }

    /// The first of some paths that leads to a module; none when none of them speaks of code.
    fn first<'m>(
        &self,
        name: Vec<String>,
        paths: Vec<(&'m str, Range<usize>)>,
    ) -> Option<Settled<'m>> {
        let paths: Vec<_> = paths
            .into_iter()
            .filter(|(path, _)| is_code(path))
            .collect();
        let modules = &self.repository.modules;
        let there = paths.iter().find_map(|(path, _)| {
            let mut sources = self.sources(path).into_iter();
            sources.find_map(|path| modules.module(self.directory, &path))
        });
        found(name, there, paths)
    }

    /// The same for paths with a `*`, which lead to a directory.
    fn first_of_all<'m>(
        &self,
        name: Vec<String>,
        paths: Vec<(&'m str, Range<usize>)>,
    ) -> Option<Settled<'m>> {
        let paths: Vec<_> = paths
            .into_iter()
            .filter(|(path, _)| is_code(path))
            .collect();
        let modules = &self.repository.modules;
        let there = paths.iter().find_map(|(path, _)| {
            let mut sources = self.sources(path).into_iter();
            sources.find_map(|path| modules.directory_of_all(self.directory, &path))
        });
        found(name, there, paths)
    }

    /// The path itself, and those of the code that a build may write it from.
    fn sources(&self, path: &str) -> Vec<String> {
        let mut found = vec![path.to_owned()];
        if let Some((written, from)) = &self.names.built {
            let own = child(self.directory, path);
            let inside = own.and_then(|own| Some(below(written, &own)?.to_owned()));
            let there = inside.and_then(|inside| {
                let from = below_directory(self.directory, from)?;
                Some(format!("{from}{inside}"))
            });
            found.extend(there);
        }
        let own = path.trim_start_matches("./");
        if let Some((first, rest)) = own.split_once('/')
            && BUILT.contains(&first)
        {
            found.push(format!("{SOURCE}/{rest}"));
        }
        found
    }
}

fn found(
    name: Vec<String>,
    there: Option<Directory>,
    mut paths: Vec<(&str, Range<usize>)>,
) -> Option<Settled<'_>> {
    match there {
        Some(there) => Some(Ok((name, there))),
        None if paths.is_empty() => None,
        None => Some(Err(paths.swap_remove(0))),
    }
}

/// The paths that an entry of `exports` may lead to, whatever is asked for.
fn targets<'m>(own: &'m Json<'_>) -> Vec<(&'m str, Range<usize>)> {
    let mut found = Vec::new();
    let mut waiting = vec![own];
    while let Some(own) = waiting.pop() {
        if let Some(text) = own.text() {
            found.push((text, own.span()));
        }
        waiting.extend(own.values().iter().rev());
        waiting.extend(own.entries().iter().rev().map(|entry| &entry.value));
    }
    found
}

/// The module that a name in a package stands for.
fn module_in(name: &str) -> Vec<String> {
    let own = RelativePath::parse(name);
    own.map(|own| module_of(&own)).unwrap_or_default()
}

pub(super) fn segments(path: &str) -> Vec<String> {
    let parts = path.split('/').filter(|part| !part.is_empty());
    parts.map(str::to_owned).collect()
}

/// What stands behind a directory in a path below it.
fn below<'p>(directory: &Directory, path: &'p RelativePath) -> Option<&'p str> {
    let Some(above) = directory.path() else {
        return Some(path.as_str());
    };
    path.as_str()
        .strip_prefix(above.as_str())?
        .strip_prefix('/')
}

/// The path of a directory as another one around it writes it, with a `/` at its end.
fn below_directory(above: &Directory, directory: &Directory) -> Option<String> {
    if above == directory {
        return Some(String::new());
    }
    Some(format!("{}/", below(above, directory.path()?)?))
}
