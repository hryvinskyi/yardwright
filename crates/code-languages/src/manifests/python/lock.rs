//! The versions that the lock files of uv and Poetry hold.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::gaps::Gap;
use yw_code_model::names::Directory;

use super::names::normalized;
use crate::manifests::ManifestFiles;
use crate::manifests::paths::above;
use crate::manifests::toml::Manifest;

pub(super) fn is_lock(file_name: &str) -> bool {
    matches!(file_name, "uv.lock" | "poetry.lock")
}

/// The versions by the names of distributions, for each directory that has a lock file.
pub(super) struct Locks(BTreeMap<Directory, BTreeMap<String, BTreeSet<String>>>);

impl Locks {
    pub(super) fn read(files: &ManifestFiles, gaps: &mut Vec<Gap>) -> Self {
        let mut locks: BTreeMap<Directory, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
        for (path, bytes) in files.texts_of(is_lock) {
            let lock = match Manifest::read(path, bytes) {
                Ok(lock) => lock,
                Err(gap) => {
                    gaps.push(gap);
                    continue;
                }
            };
            let held = locks.entry(path.directory()).or_default();
            for package in lock.root().tables("package") {
                if let (Some(name), Some(version)) = (package.text("name"), package.text("version"))
                {
                    let versions = held.entry(normalized(name)).or_default();
                    versions.insert(version.to_owned());
                }
            }
        }
        Self(locks)
    }

    /// The versions of a distribution by the lock file of a directory, or of the nearest one above,
    /// as a member of a workspace has none of its own.
    pub(super) fn versions(&self, directory: &Directory, name: &str) -> Vec<String> {
        let mut around = std::iter::once(directory.clone()).chain(above(directory));
        let held = around.find_map(|directory| self.0.get(&directory));
        let versions = held.and_then(|held| held.get(&normalized(name)));
        versions.into_iter().flatten().cloned().collect()
    }
}
