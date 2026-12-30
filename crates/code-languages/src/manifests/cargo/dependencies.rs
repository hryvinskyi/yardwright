//! What a package is built from.

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Directory;
use yw_code_model::packages::Dependency;

use super::is_inherited;
use super::roots::code_name;
use super::{MANIFEST, Repository};
use crate::manifests::paths::{child, resolved};
use crate::manifests::toml::{Entry, Manifest, Table};

/// The tables of dependencies, and whether only the development of the package needs them.
const TABLES: [(&str, bool); 5] = [
    ("dependencies", false),
    ("dev-dependencies", true),
    ("dev_dependencies", true),
    ("build-dependencies", false),
    ("build_dependencies", false),
];

/// The dependencies of a package. `locked` is the directory of the lock file that holds for it.
pub(super) fn dependencies(
    repository: &Repository<'_>,
    directory: &Directory,
    manifest: &Manifest<'_>,
    workspace: Option<(&Directory, &Manifest<'_>)>,
    locked: &Directory,
    gaps: &mut Vec<Gap>,
) -> Vec<Dependency> {
    let mut found = Vec::new();
    for (own, development) in tables(manifest) {
        for entry in own.entries() {
            let stated = if is_inherited(&entry) {
                let above = workspace.and_then(|(above, own)| {
                    let tables = own.root().table("workspace")?.table("dependencies")?;
                    Some((above, own, tables.get(entry.key())?))
                });
                let Some(above) = above else {
                    let at = Some(entry.key_span());
                    gaps.push(manifest.gap(GapReason::VersionUnknown, at, entry.key()));
                    continue;
                };
                above
            } else {
                (directory, manifest, entry)
            };
            let (from, by, entry) = stated;
            let dependency = read(repository, from, by, entry);
            let dependency = Dependency {
                locked: repository.locks.versions(locked, &dependency.name),
                development,
                ..dependency
            };
            if !found.contains(&dependency) {
                found.push(dependency);
            }
        }
    }
    found
}

/// The tables of dependencies, those for some targets only among them.
fn tables<'m>(manifest: &'m Manifest<'_>) -> Vec<(Table<'m>, bool)> {
    let root = manifest.root();
    let targets = root.table("target");
    let targets = targets.iter().flat_map(Table::entries);
    let mut tables = Vec::new();
    for own in std::iter::once(root.clone()).chain(targets.filter_map(|own| own.table())) {
        for (name, development) in TABLES {
            tables.extend(own.table(name).map(|table| (table, development)));
        }
    }
    tables
}

/// What the manifest of a directory says of one dependency.
fn read(
    repository: &Repository<'_>,
    directory: &Directory,
    manifest: &Manifest<'_>,
    entry: Entry<'_>,
) -> Dependency {
    let own = entry.table();
    let field = |name| own.as_ref().and_then(|own| own.text(name));
    let renamed = field("package");
    let name = renamed.unwrap_or(entry.key());
    let local = field("path")
        .and_then(|path| resolved(directory, path))
        .filter(|there| {
            let manifest = child(there, MANIFEST);
            manifest.is_some_and(|path| repository.files.has_file(&path))
        });
    let there = local.as_ref().and_then(|own| repository.manifests.get(own));
    let imported_as = match (renamed, there) {
        (Some(_), _) => entry.key().replace('-', "_"),
        (None, Some(there)) => code_name(there).unwrap_or_else(|| name.replace('-', "_")),
        (None, None) => name.replace('-', "_"),
    };
    Dependency {
        name: name.to_owned(),
        imported_as: if imported_as == name {
            Vec::new()
        } else {
            vec![vec![imported_as]]
        },
        requirement: entry.text().or_else(|| field("version")).map(str::to_owned),
        locked: Vec::new(),
        local,
        development: false,
        site: manifest.site(entry.key_span()),
        manifest: manifest.path().clone(),
    }
}
