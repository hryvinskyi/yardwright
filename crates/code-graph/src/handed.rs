//! What a manifest of a build says of the commit, and how such a file is read.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use serde::de::DeserializeOwned;
use yw_code_model::snapshot::Revision;

use crate::error::Result;
use crate::git::Repo;
use crate::mismatch::Mismatch;

/// The largest manifest of a build that is read, in bytes.
const MOST_MANIFEST_BYTES: u64 = 32 * 1024 * 1024;

/// The longest name of a program, of a version or of a root, in bytes.
const MOST_NAME_BYTES: usize = 512;

/// Opens a file that somebody handed over, if it is not larger than this.
pub(crate) fn open(path: &Path, most: u64, what: &'static str) -> Result<File> {
    let file = File::open(path)?;
    if file.metadata()?.len() > most {
        return Err(Mismatch::TooMuch(what).into());
    }
    Ok(file)
}

/// Reads a manifest.
pub(crate) fn manifest<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file = open(path, MOST_MANIFEST_BYTES, "the manifest")?;
    let read = serde_json::from_reader(BufReader::new(file));
    Ok(read.map_err(|error| Mismatch::manifest(&error))?)
}

/// Holds the names of a manifest to what a name can be.
pub(crate) fn check_names(names: &[(&'static str, &str)]) -> Result<()> {
    for (what, name) in names {
        if name.is_empty() || name.len() > MOST_NAME_BYTES || name.chars().any(char::is_control) {
            return Err(Mismatch::Name(what).into());
        }
    }
    Ok(())
}

/// The commit of this full name. A name that moves, as that of a branch, says nothing of what was
/// built.
pub(crate) fn commit(repo: &Repo, name: &str) -> Result<Revision> {
    let commit = repo.revision(name).ok();
    let commit = commit.filter(|commit| commit.as_str() == name);
    Ok(commit.ok_or_else(|| Mismatch::Revision(name.to_owned()))?)
}
