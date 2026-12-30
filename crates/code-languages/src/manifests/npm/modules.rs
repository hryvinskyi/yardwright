//! The modules of a repository, and what the paths in manifests lead to.

use std::collections::HashSet;

use yw_code_model::names::{Directory, RelativePath};

use crate::manifests::ManifestFiles;
use crate::manifests::paths::{child, resolved};
use crate::typescript::{is_source, module_of};

/// Every file of a repository that holds code.
pub(super) struct Modules<'f> {
    files: &'f ManifestFiles,
    modules: HashSet<String>,
}

impl<'f> Modules<'f> {
    pub(super) fn of(files: &'f ManifestFiles) -> Self {
        let own = files.paths().filter(|path| is_source(path.file_name()));
        let modules = own.map(|path| module_of(path).join("/")).collect();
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
        let is_there = self.modules.contains(&own);
        is_there.then(|| Directory::try_from(own).ok()).flatten()
    }

    /// The directory that a path in a manifest names; none when nothing stands there.
    pub(super) fn directory(&self, directory: &Directory, path: &str) -> Option<Directory> {
        let own = resolved(directory, path)?;
        self.files.below(&own).next()?;
        Some(own)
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

/// Whether a path in a manifest speaks of code. One without an ending may.
pub(super) fn is_code(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    is_source(name) || !name.contains('.') || name.trim_matches('.').is_empty()
}
