//! Packages of Composer.
//!
//! Every manifest of the repository is a package, whether or not another one names it, since its
//! code stands in the repository all the same.

mod dependencies;
mod lock;
mod namespaces;
mod roots;

use std::collections::BTreeMap;

use yw_code_model::names::{Directory, Ecosystem};
use yw_code_model::packages::Package;

use super::json::Form;
use super::manifest::Manifest;
use super::{ManifestFiles, ManifestReader, ManifestReport};
use dependencies::dependencies;
use lock::Lock;
use roots::roots;

const MANIFEST: &str = "composer.json";
const LOCK: &str = "composer.lock";

/// The name that Composer gives to a package whose manifest has none.
const NAMELESS: &str = "__root__";

/// Reads `composer.json` and `composer.lock`.
pub(crate) struct ComposerReader;

/// Everything that the files of a repository say to one package.
struct Repository<'f> {
    manifests: BTreeMap<Directory, Manifest<'f>>,
    locks: BTreeMap<Directory, Lock>,
}

impl ManifestReader for ComposerReader {
    fn ecosystem(&self) -> Ecosystem {
        Ecosystem::composer()
    }

    fn reads(&self, file_name: &str) -> bool {
        matches!(file_name, MANIFEST | LOCK)
    }

    fn packages(&self, files: &ManifestFiles) -> ManifestReport {
        let mut gaps = Vec::new();
        let mut read = |name| {
            let mut found = BTreeMap::new();
            for (path, bytes) in files.named(name) {
                match Manifest::read(path, bytes, Form::Strict) {
                    Ok(manifest) => {
                        found.insert(path.directory(), manifest);
                    }
                    Err(gap) => gaps.push(gap),
                }
            }
            found
        };
        let manifests = read(MANIFEST);
        let locks = read(LOCK);
        let locks = locks
            .iter()
            .map(|(own, lock)| (own.clone(), Lock::of(lock)));
        let repository = Repository {
            manifests,
            locks: locks.collect(),
        };
        let packages = repository
            .manifests
            .iter()
            .map(|(directory, manifest)| Package {
                name: manifest.name().unwrap_or(NAMELESS).to_owned(),
                version: manifest
                    .root()
                    .get("version")
                    .and_then(|own| Some(own.text()?.to_owned())),
                ecosystem: Ecosystem::composer(),
                directory: directory.clone(),
                manifest: manifest.path().clone(),
                roots: roots(files, directory, manifest, &mut gaps),
                dependencies: dependencies(&repository, directory, manifest),
                features: BTreeMap::new(),
            });
        let packages = packages.collect();
        gaps.sort_by(|one, other| (&one.path, one.site).cmp(&(&other.path, other.site)));
        ManifestReport { packages, gaps }
    }
}
