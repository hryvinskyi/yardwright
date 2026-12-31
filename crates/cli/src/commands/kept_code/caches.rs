//! The directories in which what was learned of the code of one working tree lies.

use std::fmt;
use std::fs::{self, DirEntry, FileType};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use yw_code_model::digest::Digest;

use super::Place;

/// The files that lie beside the directories: all of a tree was kept in them before it had any.
const BESIDE: [&str; 6] = [
    "graph.sqlite3",
    "graph.sqlite3-wal",
    "graph.sqlite3-shm",
    "graph-v3.sqlite3",
    "graph-v3.sqlite3-wal",
    "graph-v3.sqlite3-shm",
];

/// The directories of one working tree.
#[derive(Debug, Clone)]
pub struct Caches {
    directory: PathBuf,
}

/// What could not be deleted.
#[derive(Debug, PartialEq, Eq)]
pub struct Undeleted(Vec<PathBuf>);

impl fmt::Display for Undeleted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let paths: Vec<_> = self
            .0
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        write!(
            f,
            "What was learned of the code before could not be deleted. It is not read again; delete it yourself: {}.",
            paths.join(", ")
        )
    }
}

impl Caches {
    /// The directories under `directory`.
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    /// Those of the tree that has this `key`, in the state directory of the client.
    pub fn of(state_base: &Path, key: &str) -> Self {
        Self::new(above(state_base).join(key))
    }

    /// Whether anything was ever learned of code in this state directory.
    pub fn are_kept_in(state_base: &Path) -> bool {
        above(state_base).is_dir()
    }

    /// The directory of a place; none when nothing is written.
    pub fn at(&self, place: &Place) -> Option<PathBuf> {
        Some(self.directory.join(place.directory()?))
    }

    /// Deletes everything but the directory that `standing` names. It is asked once all that is there was
    /// listed: a hold is written down before its directory is made, so the directory of a hold that
    /// begins meanwhile is either not on the list or named.
    ///
    /// # Errors
    /// What could not be deleted. The rest is.
    pub fn clear(&self, standing: impl FnOnce() -> Option<String>) -> Result<(), Undeleted> {
        let undeleted = |path: &Path| Undeleted(vec![path.to_owned()]);
        match fs::symlink_metadata(&self.directory) {
            Ok(found) if found.is_dir() => {}
            // Whatever a link leads to is not of yw.
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(undeleted(&self.directory)),
        }
        let listed: Vec<DirEntry> = fs::read_dir(&self.directory)
            .and_then(Iterator::collect)
            .map_err(|_| undeleted(&self.directory))?;
        let standing = standing();
        let left: Vec<PathBuf> = listed
            .into_iter()
            .filter(|entry| {
                standing
                    .as_deref()
                    .is_none_or(|name| entry.file_name() != name)
            })
            .filter(|entry| delete(entry).is_err())
            .map(|entry| entry.path())
            .collect();
        if left.is_empty() {
            Ok(())
        } else {
            Err(Undeleted(left))
        }
    }
}

/// The directory that has one for each working tree.
fn above(state_base: &Path) -> PathBuf {
    state_base.join("code")
}

/// Deletes what yw made, and leaves everything else. Another yw may delete the same at this moment.
fn delete(entry: &DirEntry) -> io::Result<()> {
    let done = entry.file_type().and_then(|kind| {
        if is_directory_of_place(entry, kind) {
            fs::remove_dir_all(entry.path())
        } else if kind.is_file() && BESIDE.iter().any(|name| entry.file_name() == *name) {
            fs::remove_file(entry.path())
        } else {
            Ok(())
        }
    });
    match done {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Whether it is a directory, and no link to one, by a name that a [`Place`] gives.
fn is_directory_of_place(entry: &DirEntry, kind: FileType) -> bool {
    let name = entry.file_name();
    let is_named = |name: &str| name == Place::OWN || Digest::parse(name).is_ok();
    kind.is_dir() && name.to_str().is_some_and(is_named)
}

#[cfg(test)]
mod tests;
