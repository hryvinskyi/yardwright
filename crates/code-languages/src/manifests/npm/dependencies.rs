//! What a package is built from.

use std::collections::HashSet;

use yw_code_model::names::Directory;
use yw_code_model::packages::Dependency;

use super::Repository;
use super::modules::segments;
use crate::manifests::json::Json;
use crate::manifests::manifest::Manifest;
use crate::manifests::paths::resolved;

/// The lists of dependencies, and whether only the development of the package needs them. A name in
/// two of them is what the earlier one says.
pub(super) const LISTS: [(&str, bool); 4] = [
    ("dependencies", false),
    ("optionalDependencies", false),
    ("peerDependencies", false),
    ("devDependencies", true),
];

/// What a requirement asks for.
enum Wanted<'m> {
    /// A version of the package of this name.
    Package(&'m str),
    /// A package that is built together with this one.
    Member(&'m str),
    /// What stands in a directory.
    Place(&'m str),
}

/// The dependencies of a package, by name, with those of the package around it that lists it: its
/// code finds these too.
pub(super) fn dependencies(
    repository: &Repository<'_>,
    directory: &Directory,
    manifest: &Manifest<'_>,
) -> Vec<Dependency> {
    let mut found: Vec<Dependency> = Vec::new();
    let mut names: HashSet<&str> = HashSet::new();
    let around = repository.workspaces.root(directory);
    let around = around.and_then(|root| Some((root, repository.manifests.get(root)?)));
    for (place, manifest) in std::iter::once((directory, manifest)).chain(around) {
        for (list, development) in LISTS {
            let own = manifest.root().get(list);
            for entry in own.map(Json::entries).unwrap_or_default() {
                let name = entry.key();
                if !names.insert(name) {
                    continue;
                }
                let requirement = entry.value.text();
                let wanted = wanted(name, requirement.unwrap_or_default());
                let local = repository.find(place, &wanted);
                let package = match wanted {
                    Wanted::Package(own) | Wanted::Member(own) => own,
                    Wanted::Place(_) => {
                        let there = local.as_ref().and_then(|own| repository.manifests.get(own));
                        there.and_then(Manifest::name).unwrap_or(name)
                    }
                };
                let is_plain = package == name && !name.contains('/');
                found.push(Dependency {
                    name: package.to_owned(),
                    imported_as: if is_plain {
                        Vec::new()
                    } else {
                        vec![segments(name)]
                    },
                    requirement: requirement.map(str::to_owned),
                    locked: repository.locks.versions(directory, package),
                    local,
                    development,
                    site: manifest.site(entry.key_span()),
                    manifest: manifest.path().clone(),
                });
            }
        }
    }
    found.sort_by(|one, other| {
        (&one.name, &one.imported_as).cmp(&(&other.name, &other.imported_as))
    });
    found
}

/// Whether the code of a package means this dependency by a name.
pub(super) fn is_imported_as(dependency: &Dependency, name: &str) -> bool {
    match dependency.imported_as.as_slice() {
        [] => dependency.name == name,
        names => names.contains(&segments(name)),
    }
}

/// Whether a dependency is asked for by the directory where it stands.
pub(super) fn names_a_place(dependency: &Dependency) -> bool {
    let requirement = dependency.requirement.as_deref().unwrap_or_default();
    matches!(wanted(&dependency.name, requirement), Wanted::Place(_))
}

fn wanted<'m>(name: &'m str, requirement: &'m str) -> Wanted<'m> {
    let Some((kind, rest)) = requirement.split_once(':') else {
        return Wanted::Package(name);
    };
    match kind {
        "npm" => Wanted::Package(package_in(rest).unwrap_or(name)),
        "workspace" if rest.starts_with('.') => Wanted::Place(rest),
        "workspace" => Wanted::Member(package_in(rest).unwrap_or(name)),
        "file" | "link" | "portal" => Wanted::Place(rest),
        _ => Wanted::Package(name),
    }
}

/// The name in `name@version`; none when it is only a version.
pub(super) fn package_in(text: &str) -> Option<&str> {
    let (place, _) = text.char_indices().skip(1).find(|(_, sign)| *sign == '@')?;
    text.get(..place)
}

impl Repository<'_> {
    /// Where the package stands that a requirement asks for, when it is one of the repository.
    fn find(&self, directory: &Directory, wanted: &Wanted<'_>) -> Option<Directory> {
        match wanted {
            Wanted::Place(path) => {
                let own = resolved(directory, path)?;
                self.manifests.contains_key(&own).then_some(own)
            }
            Wanted::Package(name) => self.workspaces.member(directory, name).cloned(),
            Wanted::Member(name) => {
                let member = self.workspaces.member(directory, name);
                // Another tool may list the packages elsewhere.
                let only = || match self.workspaces.all(name) {
                    [only] => Some(only),
                    _ => None,
                };
                member.or_else(only).cloned()
            }
        }
    }
}
