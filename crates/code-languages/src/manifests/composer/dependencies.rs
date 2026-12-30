//! What a package is built from.

use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::Dependency;

use super::Repository;
use super::lock::Lock;
use super::manifest::{Manifest, namespaces};
use crate::manifests::json::Json;
use crate::manifests::paths::{above, resolved};

/// The lists of dependencies, and whether only the development of the package needs them.
const LISTS: [(&str, bool); 2] = [("require", false), ("require-dev", true)];

/// The dependencies of a package, by name. What the platform brings, as PHP itself and its
/// extensions, is none.
pub(super) fn dependencies(
    repository: &Repository<'_>,
    directory: &Directory,
    manifest: &Manifest<'_>,
) -> Vec<Dependency> {
    let lock = repository.lock_for(directory, manifest);
    let mut found: Vec<Dependency> = Vec::new();
    for (list, development) in LISTS {
        let own = manifest.root().get(list);
        for entry in own.map(Json::entries).unwrap_or_default() {
            let name = entry.key();
            if !name.contains('/') {
                continue;
            }
            let locked = lock.and_then(|lock| lock.package(name));
            let local = repository.find(directory, manifest, name);
            let imported_as = locked.map_or_else(
                || {
                    let there = local.and_then(|own| repository.manifests.get(own));
                    namespaces(there.and_then(|own| own.root().get("autoload")))
                },
                |locked| locked.namespaces.clone(),
            );
            let version = locked.and_then(|locked| locked.version.clone());
            found.push(Dependency {
                name: name.to_owned(),
                imported_as,
                requirement: entry.value.text().map(str::to_owned),
                locked: version.into_iter().collect(),
                local: local.cloned(),
                development,
                site: manifest.site(entry.key_span()),
                manifest: manifest.path().clone(),
            });
        }
    }
    found.sort_by(|one, other| one.name.cmp(&other.name));
    found
}

impl Repository<'_> {
    /// The lock file that holds for a package: its own, or that of a package around it which was
    /// locked together with it.
    fn lock_for(&self, directory: &Directory, manifest: &Manifest<'_>) -> Option<&Lock> {
        if let Some(own) = self.locks.get(directory) {
            return Some(own);
        }
        let name = manifest.name()?;
        above(directory).find_map(|above| {
            let lock = self.locks.get(&above)?;
            let replaced = self.manifests.get(&above)?.root().get("replace");
            let is_replaced = replaced.is_some_and(|own| own.get(name).is_some());
            (is_replaced || lock.package(name).is_some()).then_some(lock)
        })
    }

    /// Where a package stands in the repository: in a directory that the manifest names for that, or
    /// in the only one that holds a package of this name.
    fn find(
        &self,
        directory: &Directory,
        manifest: &Manifest<'_>,
        name: &str,
    ) -> Option<&Directory> {
        let found = self.manifests.iter();
        let found = found.filter(|(_, own)| own.name() == Some(name));
        let found: Vec<&Directory> = found.map(|(own, _)| own).collect();
        let named = found.iter().find(|own| {
            let mut patterns = patterns(directory, manifest).into_iter();
            patterns.any(|pattern| matches(&pattern, own))
        });
        if let [only] = found.as_slice() {
            return Some(only);
        }
        named.copied()
    }
}

/// The directories in which a manifest says that packages stand, with `*` for any part of a name.
fn patterns(directory: &Directory, manifest: &Manifest<'_>) -> Vec<Directory> {
    let Some(all) = manifest.root().get("repositories") else {
        return Vec::new();
    };
    let named = all.entries().iter().map(|entry| &entry.value);
    let paths = all.values().iter().chain(named).filter(|own| {
        let kind = own.get("type").and_then(Json::text);
        kind == Some("path")
    });
    paths
        .filter_map(|own| resolved(directory, own.get("url")?.text()?))
        .collect()
}

fn matches(pattern: &Directory, directory: &Directory) -> bool {
    let parts = |own: &Directory| -> Vec<String> {
        let parts = own.path().into_iter().flat_map(RelativePath::parts);
        parts.map(str::to_owned).collect()
    };
    let (pattern, own) = (parts(pattern), parts(directory));
    pattern.len() == own.len()
        && pattern
            .iter()
            .zip(&own)
            .all(|(pattern, own)| matches_part(pattern, own))
}

/// Whether a name is what a pattern describes.
fn matches_part(pattern: &str, name: &str) -> bool {
    let Some((first, others)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut pieces: Vec<&str> = others.split('*').collect();
    let last = pieces.pop().unwrap_or_default();
    for piece in pieces {
        let Some((_, behind)) = rest.split_once(piece) else {
            return false;
        };
        rest = behind;
    }
    rest.ends_with(last)
}
