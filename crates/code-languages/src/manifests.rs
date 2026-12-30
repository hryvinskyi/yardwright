//! The packages of a repository, as its manifests and lock files state them.

mod cargo;
mod composer;
mod json;
mod manifest;
mod npm;
mod paths;
mod patterns;
mod python;
mod stream;
mod text;
mod toml;

pub(crate) use cargo::CargoReader;
pub(crate) use composer::ComposerReader;
pub(crate) use npm::NpmReader;
pub(crate) use python::PythonReader;

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::gaps::Gap;
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::Package;

/// The texts of the manifests and lock files of a repository, and the paths of all its files, by
/// which a manifest that leaves something out is completed.
#[derive(Debug, Clone, Default)]
pub struct ManifestFiles {
    texts: BTreeMap<RelativePath, Vec<u8>>,
    paths: BTreeSet<RelativePath>,
}

/// What the manifests of an ecosystem say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManifestReport {
    /// The packages, by their directory.
    pub packages: Vec<Package>,
    /// What could not be read, each with the manifest it is in.
    pub gaps: Vec<Gap>,
}

/// Reads the manifests and lock files of one ecosystem.
pub trait ManifestReader: Send + Sync {
    /// The ecosystem.
    fn ecosystem(&self) -> Ecosystem;

    /// Whether a file of this name is one of its manifests or lock files.
    fn reads(&self, file_name: &str) -> bool;

    /// The packages that the manifests declare. A manifest that is broken is a gap, and the others
    /// are read as if it were not there. Files of other ecosystems are passed over.
    fn packages(&self, files: &ManifestFiles) -> ManifestReport;
}

impl ManifestFiles {
    /// No manifest yet, in a repository of these files.
    pub fn new(paths: impl IntoIterator<Item = RelativePath>) -> Self {
        Self {
            texts: BTreeMap::new(),
            paths: paths.into_iter().collect(),
        }
    }

    /// Adds the text of a manifest or a lock file.
    pub fn add(&mut self, path: RelativePath, text: Vec<u8>) {
        self.paths.insert(path.clone());
        self.texts.insert(path, text);
    }

    /// The texts of the files of this name, in the order of their paths.
    pub fn named<'a>(
        &'a self,
        file_name: &'a str,
    ) -> impl Iterator<Item = (&'a RelativePath, &'a [u8])> {
        self.texts_of(move |name| name == file_name)
    }

    /// The texts of the files whose names are asked for, in the order of their paths.
    pub fn texts_of<'a>(
        &'a self,
        is_asked: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = (&'a RelativePath, &'a [u8])> {
        self.texts
            .iter()
            .filter(move |(path, _)| is_asked(path.file_name()))
            .map(|(path, text)| (path, text.as_slice()))
    }

    /// The paths of all files, in their order.
    pub fn paths(&self) -> impl Iterator<Item = &RelativePath> {
        self.paths.iter()
    }

    /// Whether the repository has this file.
    pub fn has_file(&self, path: &RelativePath) -> bool {
        self.paths.contains(path)
    }

    /// The files that stand in a directory or below it.
    pub fn below<'a>(&'a self, directory: &'a Directory) -> impl Iterator<Item = &'a RelativePath> {
        // The paths below a directory follow each other: they all start with its path and `/`.
        let first = directory.path().cloned();
        let start = first.map_or(std::ops::Bound::Unbounded, std::ops::Bound::Excluded);
        self.paths
            .range((start, std::ops::Bound::Unbounded))
            .skip_while(move |path| !directory.holds(path) && !passed(directory, path))
            .take_while(|path| directory.holds(path))
    }
}

/// Whether a path comes after everything that stands below a directory.
fn passed(directory: &Directory, path: &RelativePath) -> bool {
    directory
        .path()
        .is_some_and(|above| !path.as_str().starts_with(above.as_str()))
}
