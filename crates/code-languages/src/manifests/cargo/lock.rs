//! The versions that lock files hold.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::gaps::Gap;
use yw_code_model::names::Directory;

use super::LOCK;
use crate::manifests::ManifestFiles;
use crate::manifests::toml::Manifest;

/// The versions of each package, by the directory of the lock file.
pub(super) struct LockFiles(BTreeMap<Directory, BTreeMap<String, BTreeSet<String>>>);

impl LockFiles {
    pub(super) fn read(files: &ManifestFiles, gaps: &mut Vec<Gap>) -> Self {
        let mut locks = BTreeMap::new();
        for (path, bytes) in files.named(LOCK) {
            let lock = match Manifest::read(path, bytes) {
                Ok(lock) => lock,
                Err(gap) => {
                    gaps.push(gap);
                    continue;
                }
            };
            let mut versions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for package in lock.root().tables("package") {
                if let (Some(name), Some(version)) = (package.text("name"), package.text("version"))
                {
                    let own = versions.entry(name.to_owned()).or_default();
                    own.insert(version.to_owned());
                }
            }
            locks.insert(path.directory(), versions);
        }
        Self(locks)
    }

    /// Every version of a package in the lock file of a directory.
    pub(super) fn versions(&self, directory: &Directory, package: &str) -> Vec<String> {
        let found = self.0.get(directory).and_then(|own| own.get(package));
        found.into_iter().flatten().cloned().collect()
    }
}
