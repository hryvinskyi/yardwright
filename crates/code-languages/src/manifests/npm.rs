//! Packages of npm, and of the tools that read the same manifest.
//!
//! Every manifest of the repository that says something of its code is a package, whether or not
//! another one lists it.

mod config;
mod dependencies;
mod lock;
mod modules;
mod roots;
mod workspaces;

use std::collections::BTreeMap;
use std::ops::Range;

use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::Package;

use super::json::{Form, Json};
use super::manifest::Manifest;
use super::{ManifestFiles, ManifestReader, ManifestReport};
use config::Configs;
use dependencies::dependencies;
use lock::Locks;
use modules::Modules;
use roots::roots;
use workspaces::Workspaces;

const MANIFEST: &str = "package.json";

/// What the package is called at the root of a repository whose manifest has no name.
const NAMELESS: &str = "root";

/// Reads `package.json`, the lock files of npm, pnpm and Yarn, and what `tsconfig.json` says of the
/// names of modules.
pub(crate) struct NpmReader;

/// Everything that the files of a repository say to one package.
struct Repository<'f> {
    modules: Modules<'f>,
    manifests: BTreeMap<Directory, Manifest<'f>>,
    configs: Configs<'f>,
    locks: Locks,
    workspaces: Workspaces,
}

impl ManifestReader for NpmReader {
    fn ecosystem(&self) -> Ecosystem {
        Ecosystem::npm()
    }

    fn reads(&self, file_name: &str) -> bool {
        file_name == MANIFEST || config::is_config(file_name) || lock::is_lock(file_name)
    }

    fn packages(&self, files: &ManifestFiles) -> ManifestReport {
        let mut gaps = Vec::new();
        let mut manifests = BTreeMap::new();
        for (path, bytes) in files.named(MANIFEST) {
            match Manifest::read(path, bytes, Form::Strict) {
                Ok(manifest) if is_package(&manifest) => {
                    manifests.insert(path.directory(), manifest);
                }
                Ok(_) => {}
                Err(gap) => gaps.push(gap),
            }
        }
        let repository = Repository {
            modules: Modules::of(files),
            configs: Configs::read(files, &manifests, &mut gaps),
            locks: Locks::read(files, &mut gaps),
            workspaces: Workspaces::of(&manifests),
            manifests,
        };
        let packages = repository
            .manifests
            .iter()
            .map(|(directory, manifest)| Package {
                name: name_of(directory, manifest).to_owned(),
                version: manifest
                    .root()
                    .get("version")
                    .and_then(|own| Some(own.text()?.to_owned())),
                ecosystem: Ecosystem::npm(),
                directory: directory.clone(),
                manifest: manifest.path().clone(),
                roots: roots(&repository, directory, manifest, &mut gaps),
                dependencies: dependencies(&repository, directory, manifest),
                features: BTreeMap::new(),
            });
        let packages = packages.collect();
        gaps.sort_by(|one, other| (&one.path, one.site).cmp(&(&other.path, other.site)));
        // One configuration may be read for many packages.
        gaps.dedup();
        ManifestReport { packages, gaps }
    }
}

/// Whether a manifest is of a package. One may stand in a directory only to say how the files there
/// are read.
fn is_package(manifest: &Manifest<'_>) -> bool {
    let root = manifest.root();
    let lists = dependencies::LISTS.iter().map(|(list, _)| *list);
    let mut says = lists.chain(["workspaces"]);
    manifest.name().is_some() || says.any(|own| root.get(own).is_some())
}

fn name_of<'m>(directory: &'m Directory, manifest: &'m Manifest<'_>) -> &'m str {
    let place = || directory.path().map_or(NAMELESS, RelativePath::file_name);
    manifest.name().unwrap_or_else(place)
}

/// The texts that a value holds in a list, each with its place.
fn listed<'m>(own: Option<&'m Json<'_>>) -> Vec<(&'m str, Range<usize>)> {
    own.map(Json::texts).unwrap_or_default()
}
