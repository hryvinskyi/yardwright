//! Which packages are built together.

use std::collections::BTreeMap;

use yw_code_model::names::{Directory, RelativePath};

use super::listed;
use crate::manifests::json::Json;
use crate::manifests::manifest::Manifest;
use crate::manifests::paths::{above, resolved};
use crate::manifests::patterns::matches_path;

/// The packages of a repository by the one around them that lists them.
pub(super) struct Workspaces {
    /// The package that lists a package.
    roots: BTreeMap<Directory, Directory>,
    /// Where the packages of a name stand.
    named: BTreeMap<String, Vec<Directory>>,
}

/// The directories that a manifest takes in, and those that it leaves out again.
struct Members {
    patterns: Vec<(bool, Vec<String>)>,
}

impl Workspaces {
    pub(super) fn of(manifests: &BTreeMap<Directory, Manifest<'_>>) -> Self {
        let mut members = BTreeMap::new();
        for (directory, manifest) in manifests {
            if let Some(own) = manifest.root().get("workspaces") {
                members.insert(directory, Members::of(directory, own));
            }
        }
        let mut roots = BTreeMap::new();
        let mut named: BTreeMap<String, Vec<Directory>> = BTreeMap::new();
        for (directory, manifest) in manifests {
            let parts = parts(directory);
            let root = above(directory)
                .find(|above| members.get(above).is_some_and(|own| own.holds(&parts)));
            if let Some(root) = root {
                roots.insert(directory.clone(), root);
            }
            if let Some(name) = manifest.name() {
                let own = named.entry(name.to_owned()).or_default();
                own.push(directory.clone());
            }
        }
        Self { roots, named }
    }

    /// The package that lists the one in a directory.
    pub(super) fn root(&self, directory: &Directory) -> Option<&Directory> {
        self.roots.get(directory)
    }

    /// Where a package of this name stands that is built together with the one in a directory.
    pub(super) fn member(&self, directory: &Directory, name: &str) -> Option<&Directory> {
        let whole = |own| self.roots.get(own).unwrap_or(own);
        let mut found = self.all(name).iter();
        found.find(|own| *own != directory && whole(own) == whole(directory))
    }

    /// Where the packages of this name stand.
    pub(super) fn all(&self, name: &str) -> &[Directory] {
        self.named.get(name).map(Vec::as_slice).unwrap_or_default()
    }
}

impl Members {
    fn of(directory: &Directory, own: &Json<'_>) -> Self {
        let listed = listed(own.get("packages").or(Some(own))).into_iter();
        let patterns = listed.filter_map(|(text, _)| {
            let kept = text.strip_prefix('!');
            let own = resolved(directory, kept.unwrap_or(text))?;
            Some((kept.is_none(), parts(&own)))
        });
        Self {
            patterns: patterns.collect(),
        }
    }

    fn holds(&self, directory: &[String]) -> bool {
        // What is written later counts more.
        let mut patterns = self.patterns.iter().rev();
        let found = patterns.find(|(_, pattern)| matches_path(pattern, directory));
        found.is_some_and(|(is_taken, _)| *is_taken)
    }
}

fn parts(directory: &Directory) -> Vec<String> {
    let parts = directory.path().into_iter().flat_map(RelativePath::parts);
    parts.map(str::to_owned).collect()
}
