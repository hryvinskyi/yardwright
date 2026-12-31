//! Packages of Python.
//!
//! A directory is a package when a `pyproject.toml` or a `setup.cfg` there names it or says what it
//! needs, or when files of requirements stand in it. Without a name it is called as its directory.

mod lock;
mod names;
mod pyproject;
mod requirements;
mod setup;

use std::collections::BTreeMap;

use yw_code_model::gaps::Gap;
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package, Reach, SourceRoot};

use super::paths::resolved;
use super::{ManifestFiles, ManifestReader, ManifestReport};
use lock::Locks;
use names::normalized;
use pyproject::{Declared, Project, Source};
use setup::Setup;

const PYPROJECT: &str = "pyproject.toml";
const SETUP: &str = "setup.cfg";

/// Reads `pyproject.toml`, `setup.cfg`, files of requirements and the lock files of uv and Poetry.
pub(crate) struct PythonReader;

/// What the manifests of one directory say of the package there.
struct Named<'f> {
    name: String,
    version: Option<String>,
    manifest: &'f RelativePath,
}

impl<'f> Named<'f> {
    /// A package that this manifest speaks of without a name, called as its directory.
    fn as_directory(manifest: &'f RelativePath, version: Option<String>) -> Self {
        let directory = manifest.directory();
        let name = directory.path().map(RelativePath::file_name);
        Self {
            name: name.unwrap_or("root").to_owned(),
            version,
            manifest,
        }
    }
}

impl ManifestReader for PythonReader {
    fn ecosystem(&self) -> Ecosystem {
        Ecosystem::python()
    }

    fn reads(&self, file_name: &str) -> bool {
        matches!(file_name, PYPROJECT | SETUP)
            || lock::is_lock(file_name)
            || requirements::is_requirements(file_name)
    }

    fn packages(&self, files: &ManifestFiles) -> ManifestReport {
        let mut gaps = Vec::new();
        let mut named: BTreeMap<Directory, Named<'_>> = BTreeMap::new();
        // What is a package without a name of its own, unless another manifest there states one.
        let mut unnamed: BTreeMap<Directory, Named<'_>> = BTreeMap::new();
        let mut declared: BTreeMap<Directory, Vec<Declared>> = BTreeMap::new();
        let mut sources: BTreeMap<Directory, BTreeMap<String, Source>> = BTreeMap::new();
        for (path, bytes) in files.named(PYPROJECT) {
            match Project::read(path, bytes) {
                Ok(project) => {
                    let directory = path.directory();
                    let version = project.version;
                    if let Some(name) = project.name {
                        let own = Named {
                            name,
                            version,
                            manifest: path,
                        };
                        named.insert(directory.clone(), own);
                    } else if !project.dependencies.is_empty() {
                        let own = Named::as_directory(path, version);
                        unnamed.insert(directory.clone(), own);
                    }
                    declared.insert(directory.clone(), project.dependencies);
                    sources.insert(directory, project.sources);
                }
                Err(gap) => gaps.push(gap),
            }
        }
        for (path, bytes) in files.named(SETUP) {
            match Setup::read(path, bytes) {
                Ok(setup) => {
                    let directory = path.directory();
                    if let Some(name) = setup.name {
                        named.entry(directory.clone()).or_insert(Named {
                            name,
                            version: None,
                            manifest: path,
                        });
                    } else if !setup.dependencies.is_empty() || !setup.gaps.is_empty() {
                        let own = Named::as_directory(path, None);
                        unnamed.entry(directory.clone()).or_insert(own);
                    }
                    let own = declared.entry(directory).or_default();
                    own.extend(setup.dependencies);
                    gaps.extend(setup.gaps);
                }
                Err(gap) => gaps.push(gap),
            }
        }
        for (path, bytes) in files.texts_of(requirements::is_requirements) {
            match requirements::read(path, bytes) {
                Ok(found) => {
                    let directory = path.directory();
                    let own = Named::as_directory(path, None);
                    unnamed.entry(directory.clone()).or_insert(own);
                    declared.entry(directory).or_default().extend(found);
                }
                Err(gap) => gaps.push(gap),
            }
        }
        for (directory, own) in unnamed {
            named.entry(directory).or_insert(own);
        }
        let locks = Locks::read(files, &mut gaps);
        let members = members(&named);
        let packages = named
            .iter()
            .map(|(directory, own)| {
                let sources = sources.get(directory);
                let found = declared.remove(directory).unwrap_or_default();
                let found = found.into_iter().map(|one| {
                    let local = local(directory, &one, sources, &members);
                    let locked = locks.versions(directory, &one.name);
                    dependency(one, local, locked)
                });
                Package {
                    name: own.name.clone(),
                    version: own.version.clone(),
                    ecosystem: Ecosystem::python(),
                    directory: directory.clone(),
                    manifest: own.manifest.clone(),
                    roots: roots(files, directory),
                    dependencies: found.collect(),
                    features: BTreeMap::new(),
                }
            })
            .collect();
        gaps.sort_by(|one: &Gap, other: &Gap| {
            (&one.path, one.site).cmp(&(&other.path, other.site))
        });
        ManifestReport { packages, gaps }
    }
}

/// The directories of the packages of the repository, by the names under which they are asked for.
fn members(named: &BTreeMap<Directory, Named<'_>>) -> BTreeMap<String, Directory> {
    let members = named.iter();
    members
        .map(|(directory, own)| (normalized(&own.name), directory.clone()))
        .collect()
}

/// The directory of a dependency that stands in the repository.
fn local(
    directory: &Directory,
    one: &Declared,
    sources: Option<&BTreeMap<String, Source>>,
    members: &BTreeMap<String, Directory>,
) -> Option<Directory> {
    let name = normalized(&one.name);
    if let Some(path) = &one.path {
        return resolved(directory, path);
    }
    match sources?.get(&name)? {
        Source::Workspace => members.get(&name).cloned(),
        Source::Path(path) => resolved(directory, path),
    }
}

fn dependency(one: Declared, local: Option<Directory>, locked: Vec<String>) -> Dependency {
    Dependency {
        imported_as: names::imported_as(&one.name),
        name: one.name,
        requirement: one.requirement,
        locked,
        local,
        development: one.development,
        site: one.site,
        manifest: one.manifest,
    }
}

/// Where the code of a package stands: below `src/` when there is one, else beside the manifest.
fn roots(files: &ManifestFiles, directory: &Directory) -> Vec<SourceRoot> {
    let source = resolved(directory, "src");
    let source = source.filter(|source| files.below(source).next().is_some());
    vec![SourceRoot {
        directory: source.unwrap_or_else(|| directory.clone()),
        prefix: Vec::new(),
        each_file_alone: false,
        test: false,
        reach: Reach::default(),
    }]
}
