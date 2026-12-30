//! What differs between two states of a repository, file by file and package by package.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use yw_code_model::answer::DependencyChange;
use yw_code_model::digest::Digest;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::{Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::reader::GraphReader;

use crate::error::EngineError;
use crate::explore::Unlimited;
use crate::lookups::Lookups;

/// What differs between two states of one repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Delta {
    /// The files that are new, gone, renamed or have other bytes, in the order of their paths.
    pub files: Vec<FileChange>,
    /// The packages that are needed otherwise, each with the manifest that names it.
    pub dependencies: Vec<(RelativePath, DependencyChange)>,
    /// The manifests that say otherwise which packages there are and how their code is named.
    pub configuration: Vec<RelativePath>,
    /// The documents that describe an interface otherwise.
    pub interfaces: Vec<RelativePath>,
    /// The files of which something else is known although they did not change. Two states do not
    /// tell it: whoever took in the evidence adds them.
    pub evidence: Vec<RelativePath>,
}

/// A file that is not the same in both states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    /// Its path before; none when it is new.
    pub before: Option<RelativePath>,
    /// Its path after; none when it is gone.
    pub after: Option<RelativePath>,
}

impl Delta {
    /// Compares two states. A file that has the bytes of one that is gone, and is the only one that
    /// has them, is that file under another path.
    ///
    /// # Errors
    /// [`EngineError::Read`] when one of the states cannot be read.
    pub fn between<B, A>(before: &B, after: &A) -> Result<Self, EngineError>
    where
        B: GraphReader + ?Sized,
        A: GraphReader + ?Sized,
    {
        let (before, after) = (
            Lookups::new(before, &Unlimited),
            Lookups::new(after, &Unlimited),
        );
        let packages = (before.packages()?, after.packages()?);
        Ok(Self {
            files: changed_files(&contents(&before)?, &contents(&after)?),
            dependencies: changed_dependencies(&packages.0, &packages.1),
            configuration: changed_manifests(&packages.0, &packages.1),
            interfaces: changed_documents(&before.interfaces()?, &after.interfaces()?),
            evidence: Vec::new(),
        })
    }

    /// Says that a file which is gone and one that is new are one file, as a history knows it. It
    /// changes nothing when one of them is there in both states.
    #[must_use]
    pub fn with_renamed(mut self, before: &RelativePath, after: &RelativePath) -> Self {
        let gone = FileChange {
            before: Some(before.clone()),
            after: None,
        };
        let new = FileChange {
            before: None,
            after: Some(after.clone()),
        };
        if self.files.contains(&gone) && self.files.contains(&new) {
            self.files.retain(|file| *file != gone && *file != new);
            self.files.push(FileChange {
                before: Some(before.clone()),
                after: Some(after.clone()),
            });
            self.files
                .sort_by(|one, other| one.path().cmp(&other.path()));
        }
        self
    }
}

impl FileChange {
    fn path(&self) -> Option<&RelativePath> {
        self.before.as_ref().or(self.after.as_ref())
    }
}

fn contents<R: GraphReader + ?Sized>(
    lookups: &Lookups<'_, R>,
) -> Result<BTreeMap<RelativePath, Digest>, EngineError> {
    let files = lookups.files()?.into_iter();
    Ok(files
        .map(|row| (row.file.path.clone(), row.file.content))
        .collect())
}

fn changed_files(
    before: &BTreeMap<RelativePath, Digest>,
    after: &BTreeMap<RelativePath, Digest>,
) -> Vec<FileChange> {
    let gone = only_in(before, after);
    let new = only_in(after, before);
    let mut files: Vec<FileChange> = Vec::new();
    for (path, content) in before {
        let renamed = match (gone.get(content), new.get(content)) {
            (Some(gone), Some(new)) if gone.as_slice() == [path] => match new.as_slice() {
                [new] => Some((*new).clone()),
                _ => None,
            },
            _ => None,
        };
        let is_there = after.get(path);
        if is_there != Some(content) {
            files.push(FileChange {
                before: Some(path.clone()),
                after: is_there.map(|_| path.clone()).or(renamed),
            });
        }
    }
    let taken: BTreeSet<RelativePath> =
        files.iter().filter_map(|file| file.after.clone()).collect();
    for path in after.keys() {
        if !before.contains_key(path) && !taken.contains(path) {
            files.push(FileChange {
                before: None,
                after: Some(path.clone()),
            });
        }
    }
    files.sort_by(|one, other| one.path().cmp(&other.path()));
    files
}

/// The paths that only the first state has, by what the files hold.
fn only_in<'p>(
    one: &'p BTreeMap<RelativePath, Digest>,
    other: &BTreeMap<RelativePath, Digest>,
) -> BTreeMap<Digest, Vec<&'p RelativePath>> {
    let mut only: BTreeMap<Digest, Vec<&RelativePath>> = BTreeMap::new();
    for (path, content) in one {
        if !other.contains_key(path) {
            only.entry(*content).or_default().push(path);
        }
    }
    only
}

/// A dependency by what names it.
type Needed<'p> = (&'p RelativePath, &'p Ecosystem, &'p str);

/// The versions of every dependency: the locked ones, or else what the manifest admits.
fn versions(packages: &[Package]) -> BTreeMap<Needed<'_>, BTreeSet<&str>> {
    let mut all: BTreeMap<Needed<'_>, BTreeSet<&str>> = BTreeMap::new();
    for package in packages {
        for dependency in &package.dependencies {
            let needed = (
                &dependency.manifest,
                &package.ecosystem,
                dependency.name.as_str(),
            );
            let versions = all.entry(needed).or_default();
            if dependency.locked.is_empty() {
                versions.extend(dependency.requirement.as_deref());
            } else {
                versions.extend(dependency.locked.iter().map(String::as_str));
            }
        }
    }
    all
}

fn changed_dependencies(
    before: &[Package],
    after: &[Package],
) -> Vec<(RelativePath, DependencyChange)> {
    let (before, after) = (versions(before), versions(after));
    let needed: BTreeSet<&Needed<'_>> = before.keys().chain(after.keys()).collect();
    let told = |versions: Option<&BTreeSet<&str>>| -> Option<Vec<String>> {
        versions.map(|all| all.iter().map(|one| (*one).to_owned()).collect())
    };
    needed
        .into_iter()
        .filter(|needed| before.get(*needed) != after.get(*needed))
        .map(|needed| {
            let (manifest, ecosystem, package) = *needed;
            let change = DependencyChange {
                ecosystem: ecosystem.clone(),
                package: package.to_owned(),
                before: told(before.get(needed)),
                after: told(after.get(needed)),
            };
            (manifest.clone(), change)
        })
        .collect()
}

/// A package without all that says nothing of how names lead to its code or out of it.
fn naming(package: &Package) -> Package {
    let dependencies = package.dependencies.iter().map(|dependency| Dependency {
        requirement: None,
        locked: Vec::new(),
        site: None,
        ..dependency.clone()
    });
    // A dependency that is new or gone is a change of its own.
    let dependencies =
        dependencies.filter(|one| one.local.is_some() || !one.imported_as.is_empty());
    Package {
        version: None,
        dependencies: dependencies.collect(),
        ..package.clone()
    }
}

fn changed_manifests(before: &[Package], after: &[Package]) -> Vec<RelativePath> {
    let of = |packages: &[Package]| -> BTreeSet<Package> { packages.iter().map(naming).collect() };
    let (before, after) = (of(before), of(after));
    let changed: BTreeSet<RelativePath> = before
        .symmetric_difference(&after)
        .map(|package| package.manifest.clone())
        .collect();
    changed.into_iter().collect()
}

fn changed_documents(before: &[InterfaceFact], after: &[InterfaceFact]) -> Vec<RelativePath> {
    let before: BTreeSet<&InterfaceFact> = before.iter().collect();
    let after: BTreeSet<&InterfaceFact> = after.iter().collect();
    let changed: BTreeSet<RelativePath> = before
        .symmetric_difference(&after)
        .map(|fact| fact.document.clone())
        .collect();
    changed.into_iter().collect()
}
