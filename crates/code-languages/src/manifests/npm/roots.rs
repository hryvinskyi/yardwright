//! Where the code of a package stands, and by which names it is imported.

use std::collections::HashSet;
use std::ops::Range;

use yw_code_model::gaps::Gap;
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::{Reach, ReachedNames, SourceRoot};

use super::Repository;
use super::config::Names;
use super::modules::{all_in, ending_of, is_code, segments};
use super::said::{Said, Unread, led};
use crate::manifests::json::Json;
use crate::manifests::manifest::Manifest;
use crate::manifests::paths::child;
use crate::typescript::module_of;

/// The entry that says what a package offers to others, and that nothing else is offered.
pub(super) const EXPORTS: &str = "exports";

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
    let names = repository.configs.names(repository, directory, gaps);
    let mut found = Vec::new();
    if let Some(name) = manifest.name() {
        let own = segments(name);
        let root = |inside: &[String], directory: Directory, names| SourceRoot {
            directory,
            prefix: [own.as_slice(), inside].concat(),
            each_file_alone: false,
            test: false,
            reach: Reach {
                names,
                own_only: false,
            },
        };
        let reading = Reading {
            repository,
            directory,
            names: &names,
        };
        let mut said = Vec::new();
        let mut unread = Vec::new();
        for offer in reading.offers(manifest) {
            match offer {
                Offer::Unread(pattern, entry, at) => {
                    gaps.push(manifest.unread_names(entry, at));
                    unread.push(pattern);
                }
                Offer::Names {
                    inside,
                    names,
                    ending,
                    takes_endings,
                    leads,
                } => {
                    let leads = match leads {
                        Leads::To(there) => vec![there],
                        Leads::Astray(path, at) => {
                            gaps.push(manifest.missing(path, at));
                            Vec::new()
                        }
                        Leads::Nowhere => Vec::new(),
                    };
                    said.push(Said {
                        prefix: inside,
                        names,
                        ending,
                        takes_endings,
                        leads,
                    });
                }
            }
        }
        let led = led(&repository.modules, directory, said, &unread);
        found.extend(
            led.into_iter()
                .map(|own| root(&own.prefix, own.directory, own.names)),
        );
        // What the name of the package itself leads to is said last.
        let others = if manifest.root().get(EXPORTS).is_some() {
            ReachedNames::Nothing
        } else {
            // Then a name behind that of the package is the path of a file.
            ReachedNames::Everything
        };
        found.push(root(&[], directory.clone(), others));
    }
    found.extend(names.roots);
    let mut seen = HashSet::new();
    found.retain(|root| seen.insert(root.clone()));
    found
}

/// What an entry of a manifest offers.
enum Offer<'m> {
    /// A name inside a package, or all names behind one.
    Names {
        inside: Vec<String>,
        names: ReachedNames,
        /// What the names are written with at their end, and whether they may be written with another
        /// ending, as [`Said`] has both.
        ending: String,
        takes_endings: bool,
        leads: Leads<'m>,
    },
    /// The names of a pattern that is not understood, with the entry as it is written.
    Unread(Unread, &'m str, Range<usize>),
}

/// Where the paths of an entry lead.
enum Leads<'m> {
    /// To this module, or to the directory of these modules.
    To(Directory),
    /// To a path where nothing stands.
    Astray(&'m str, Range<usize>),
    /// To no code.
    Nowhere,
}

struct Reading<'r> {
    repository: &'r Repository<'r>,
    directory: &'r Directory,
    names: &'r Names,
}

impl Reading<'_> {
    fn offers<'m>(&self, manifest: &'m Manifest<'_>) -> Vec<Offer<'m>> {
        let root = manifest.root();
        let itself = |paths| Offer::Names {
            inside: Vec::new(),
            names: ReachedNames::Itself,
            ending: String::new(),
            takes_endings: false,
            leads: self.first(paths),
        };
        let Some(exports) = root.get(EXPORTS) else {
            let named = ENTRIES.iter().filter_map(|entry| root.get(entry));
            return vec![itself(named.flat_map(Json::texts).collect())];
        };
        let entries = exports.entries().iter();
        let mut by_name: Vec<_> = entries.filter(|own| own.key().starts_with('.')).collect();
        if by_name.is_empty() {
            return vec![itself(targets(exports))];
        }
        // The name of the package itself leads to one module, whatever else it offers.
        by_name.sort_by_key(|own| own.key() != ".");
        let mut offers = Vec::new();
        for entry in by_name {
            let paths = targets(&entry.value);
            let name = entry.key().trim_start_matches('.').trim_start_matches('/');
            let offer = if let Some((_, behind)) = name.split_once('*') {
                let is_closed = paths.is_empty();
                if let Some(above) = all_in(name) {
                    Offer::Names {
                        inside: segments(above),
                        names: ReachedNames::Inside,
                        ending: behind.to_owned(),
                        takes_endings: paths.iter().any(|(path, _)| path.ends_with('*')),
                        leads: self.first_of_all(paths),
                    }
                } else if is_closed || is_code(name) || paths.iter().any(|(path, _)| is_code(path))
                {
                    let own = Unread::of(name, is_closed);
                    Offer::Unread(own, entry.key(), entry.key_span())
                } else {
                    continue;
                }
            } else {
                let inside = module_in(name);
                Offer::Names {
                    ending: ending_of(name, &inside),
                    inside,
                    names: ReachedNames::Itself,
                    takes_endings: true,
                    leads: self.first(paths),
                }
            };
            offers.push(offer);
        }
        offers
    }

    /// The first of some paths that leads to a module.
    fn first<'m>(&self, paths: Vec<(&'m str, Range<usize>)>) -> Leads<'m> {
        let paths: Vec<_> = paths
            .into_iter()
            .filter(|(path, _)| is_code(path))
            .collect();
        let modules = &self.repository.modules;
        let there = paths.iter().find_map(|(path, _)| {
            let mut sources = self.sources(path).into_iter();
            sources.find_map(|path| modules.module(self.directory, &path))
        });
        leads(there, paths)
    }

    /// The same for paths with a `*`, which lead to a directory.
    fn first_of_all<'m>(&self, paths: Vec<(&'m str, Range<usize>)>) -> Leads<'m> {
        let paths: Vec<_> = paths
            .into_iter()
            .filter(|(path, _)| is_code(path))
            .collect();
        let modules = &self.repository.modules;
        let there = paths.iter().find_map(|(path, _)| {
            let mut sources = self.sources(path).into_iter();
            sources.find_map(|path| modules.directory_of_all(self.directory, &path))
        });
        leads(there, paths)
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

fn leads(there: Option<Directory>, mut paths: Vec<(&str, Range<usize>)>) -> Leads<'_> {
    match there {
        Some(there) => Leads::To(there),
        None if paths.is_empty() => Leads::Nowhere,
        None => {
            let (path, at) = paths.swap_remove(0);
            Leads::Astray(path, at)
        }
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
