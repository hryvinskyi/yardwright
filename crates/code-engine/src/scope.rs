//! What of a project a caller may read.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::digest::{Digest, Digester};
use yw_code_model::names::{Directory, RelativePath, RepositoryId};

/// What of a project a caller may read. What was not opened is closed.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    /// The directories that are open in each repository, none of them inside another.
    open: BTreeMap<RepositoryId, BTreeSet<Directory>>,
    texts: bool,
    is_whole_project: bool,
}

impl Scope {
    /// Opens all of a repository.
    #[must_use]
    pub fn open(self, repository: RepositoryId) -> Self {
        self.open_below(repository, Directory::root())
    }

    /// Opens what lies in a directory of a repository and below it.
    #[must_use]
    pub fn open_below(mut self, repository: RepositoryId, directory: Directory) -> Self {
        let open = self.open.entry(repository).or_default();
        if !open.iter().any(|known| lies_in(&directory, known)) {
            open.retain(|known| !lies_in(known, &directory));
            open.insert(directory);
        }
        self
    }

    /// Admits the texts of what is open to the answers.
    #[must_use]
    pub const fn with_texts(mut self) -> Self {
        self.texts = true;
        self
    }

    /// Says that the project has no repository but those that were opened.
    #[must_use]
    pub const fn whole_project(mut self) -> Self {
        self.is_whole_project = true;
        self
    }

    /// Whether anything of a repository is open.
    pub fn reads(&self, repository: &RepositoryId) -> bool {
        self.open.contains_key(repository)
    }

    /// Whether a file of a repository is open.
    pub fn holds(&self, repository: &RepositoryId, file: &RelativePath) -> bool {
        let mut open = self.open.get(repository).into_iter().flatten();
        open.any(|directory| directory.holds(file))
    }

    /// Whether all of a repository is open.
    pub fn holds_all_of(&self, repository: &RepositoryId) -> bool {
        self.open.get(repository).is_some_and(is_everything)
    }

    /// Whether answers may show texts.
    pub const fn shows_texts(&self) -> bool {
        self.texts
    }

    /// Whether anything of the project is closed. It is said of the scope and never of a question:
    /// whether a question met something closed is itself closed.
    pub fn is_restricted(&self) -> bool {
        !self.is_whole_project || self.open.values().any(|open| !is_everything(open))
    }

    /// The digest of everything that is open.
    pub fn digest(&self) -> Digest {
        let mut digester = Digester::new();
        digester.number(self.texts.into());
        for (repository, open) in &self.open {
            digester.part(repository.as_str().as_bytes());
            digester.number(u64::try_from(open.len()).unwrap_or(u64::MAX));
            for directory in open {
                let path = directory.path().map_or("", RelativePath::as_str);
                digester.part(path.as_bytes());
            }
        }
        digester.finish()
    }

    /// The open directories of a repository.
    pub(crate) fn directories(&self, repository: &RepositoryId) -> BTreeSet<Directory> {
        self.open.get(repository).cloned().unwrap_or_default()
    }
}

/// Whether these directories are all of a repository.
pub(crate) fn is_everything(open: &BTreeSet<Directory>) -> bool {
    open.contains(&Directory::root())
}

/// Whether a directory is another one or lies in it.
pub(crate) fn lies_in(inner: &Directory, outer: &Directory) -> bool {
    inner == outer || inner.path().is_some_and(|path| outer.holds(path)) || is_root(outer)
}

fn is_root(directory: &Directory) -> bool {
    directory.path().is_none()
}
