//! Where the code of a package stands.

use std::ops::Range;

use yw_code_model::gaps::Gap;
use yw_code_model::names::Directory;
use yw_code_model::packages::{Reach, SourceRoot};

use super::namespaces::namespace;
use crate::manifests::ManifestFiles;
use crate::manifests::json::Json;
use crate::manifests::manifest::Manifest;
use crate::manifests::paths::{child, resolved};

/// The entries that say how code is loaded, and whether it is there for tests.
const LOADED: [(&str, bool); 2] = [("autoload", false), ("autoload-dev", true)];

/// The roots of the package in a directory, by their directories. A path that leads to no file
/// leaves a gap.
pub(super) fn roots(
    files: &ManifestFiles,
    directory: &Directory,
    manifest: &Manifest<'_>,
    gaps: &mut Vec<Gap>,
) -> Vec<SourceRoot> {
    let mut roots: Vec<SourceRoot> = Vec::new();
    for (entry, test) in LOADED {
        let Some(own) = manifest.root().get(entry) else {
            continue;
        };
        for (prefix, path, at) in paths(own) {
            let Some(there) = directory_of(files, directory, path) else {
                gaps.push(manifest.missing(path, at));
                continue;
            };
            // Without a prefix, it says nothing new of a directory that is a root already.
            let is_known = |root: &SourceRoot| {
                root.directory == there && (prefix.is_empty() || root.prefix == prefix)
            };
            if !roots.iter().any(is_known) {
                roots.push(SourceRoot {
                    directory: there,
                    prefix,
                    each_file_alone: false,
                    test,
                    reach: Reach::default(),
                });
            }
        }
    }
    roots.sort();
    roots
}

/// The paths of one entry, each with the namespace that stands before the path of a class in it.
fn paths<'m>(own: &'m Json<'_>) -> Vec<(Vec<String>, &'m str, Range<usize>)> {
    let mut found = Vec::new();
    let mapped = |standard| own.get(standard).map(Json::entries).unwrap_or_default();
    for entry in mapped("psr-4") {
        let texts = entry.value.texts().into_iter();
        found.extend(texts.map(|(path, at)| (namespace(entry.key()), path, at)));
    }
    // There the path of a class holds all of its namespace.
    let whole = mapped("psr-0").iter().map(|entry| &entry.value);
    let lists = ["classmap", "files"];
    let lists = lists.iter().filter_map(|list| own.get(list));
    for (path, at) in whole.chain(lists).flat_map(Json::texts) {
        found.push((Vec::new(), path, at));
    }
    found
}

/// The directory that a path names, or that holds the file that it names; none when neither is
/// there.
fn directory_of(files: &ManifestFiles, package: &Directory, path: &str) -> Option<Directory> {
    if let Some(file) = child(package, path)
        && files.has_file(&file)
    {
        return Some(file.directory());
    }
    let own = resolved(package, path)?;
    files.below(&own).next()?;
    Some(own)
}
