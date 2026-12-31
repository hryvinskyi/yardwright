//! The modules of a repository, and what the paths in manifests lead to.

use std::collections::{BTreeSet, HashMap};

use yw_code_model::names::{Directory, RelativePath};

use crate::manifests::ManifestFiles;
use crate::manifests::paths::{child, resolved};
use crate::manifests::patterns::matches_part;
use crate::typescript::{is_source, module_of};

/// Every file of a repository that holds code.
pub(super) struct Modules<'f> {
    files: &'f ManifestFiles,
    /// What stands behind the name of each module in the paths of its files.
    modules: HashMap<String, BTreeSet<String>>,
}

impl<'f> Modules<'f> {
    pub(super) fn of(files: &'f ManifestFiles) -> Self {
        let mut modules: HashMap<String, BTreeSet<String>> = HashMap::new();
        for path in files.paths().filter(|path| is_source(path.file_name())) {
            let parts = module_of(path);
            let behind = ending_of(path.as_str(), &parts);
            modules.entry(parts.join("/")).or_default().insert(behind);
        }
        Self { files, modules }
    }

    /// The module that a path in a manifest names, written as a directory; none when no file is it.
    pub(super) fn module(&self, directory: &Directory, path: &str) -> Option<Directory> {
        let own = match child(directory, path) {
            Some(file) => module_of(&file).join("/"),
            // The package itself.
            None => resolved(directory, path)?
                .path()
                .map_or_else(String::new, |path| path.as_str().to_owned()),
        };
        let is_there = self.modules.contains_key(&own);
        is_there.then(|| Directory::try_from(own).ok()).flatten()
    }

    /// The directory that a path in a manifest names; none when nothing stands there.
    pub(super) fn directory(&self, directory: &Directory, path: &str) -> Option<Directory> {
        let own = resolved(directory, path)?;
        self.has_files(&own).then_some(own)
    }

    /// Whether anything stands in a directory.
    pub(super) fn has_files(&self, directory: &Directory) -> bool {
        self.files.below(directory).next().is_some()
    }

    /// Whether a file is this module, which is written as a directory.
    pub(super) fn is_module(&self, own: &Directory) -> bool {
        let own = own.path().map_or("", RelativePath::as_str);
        self.modules.contains_key(own)
    }

    /// The endings of the files that have the name of this module themselves. The first file of a
    /// directory has not.
    pub(super) fn endings(&self, own: &Directory) -> impl Iterator<Item = &str> {
        let own = own.path().map_or("", RelativePath::as_str);
        let behind = self.modules.get(own).into_iter().flatten();
        behind
            .map(String::as_str)
            .filter(|one| one.starts_with('.'))
    }

    /// The names that a pattern describes among those of the modules in a directory. A `*` stands for
    /// any text, also for one that goes on in the next directory.
    pub(super) fn described(&self, directory: &Directory, pattern: &str) -> BTreeSet<Vec<String>> {
        let own = RelativePath::parse(pattern).ok();
        // The name of a module is written with the ending of its file or without it.
        let bare = own.map(|own| module_of(&own).join("/"));
        let depth = directory.path().map_or(0, |path| path.parts().count());
        let files = self.files.below(directory);
        let code = files.filter(|path| is_source(path.file_name()));
        let names = code.filter_map(|path| Some(module_of(path).get(depth..)?.to_vec()));
        names
            .filter(|name| {
                let written = name.join("/");
                let mut patterns = [Some(pattern), bare.as_deref()].into_iter().flatten();
                !name.is_empty() && patterns.any(|own| matches_part(own, &written))
            })
            .collect()
    }

    /// The directory of all modules that a path with one `*` stands for; none when there is no such
    /// directory, or when the names in it are not those of modules.
    pub(super) fn directory_of_all(&self, directory: &Directory, path: &str) -> Option<Directory> {
        self.directory(directory, all_in(path)?)
    }
}

/// The directory that a path with one `*` at its end names: `src/*`, `src/*.ts`, `src/*/index.ts`.
pub(super) fn all_in(path: &str) -> Option<&str> {
    let (above, rest) = path.split_once('*')?;
    let is_module = rest.is_empty() || {
        let name = format!("module{rest}");
        let path = RelativePath::parse(&name).ok();
        // Only an ending or the file of a directory is left out of the name of a module.
        path.is_some_and(|path| module_of(&path) == ["module"])
    };
    (is_module && (above.is_empty() || above.ends_with('/'))).then_some(above)
}

/// What stands in a name of a module behind the parts by which it is known here, as the ending of its
/// file; nothing when the name is written without one.
pub(super) fn ending_of(name: &str, parts: &[String]) -> String {
    let behind = name.strip_prefix(&parts.join("/"));
    behind.unwrap_or_default().to_owned()
}

/// The parts of a path.
pub(super) fn segments(path: &str) -> Vec<String> {
    let parts = path.split('/').filter(|part| !part.is_empty());
    parts.map(str::to_owned).collect()
}

/// Whether a path in a manifest speaks of code. One without an ending may.
pub(super) fn is_code(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    is_source(name) || !name.contains('.') || name.trim_matches('.').is_empty()
}
