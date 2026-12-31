//! The file by which a program that judges work learns which files are the work.

use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use yw_domain::commit::CommitSha;
use yw_supervise::{CaptureError, capture_into};

use crate::empty_place::EmptyPlace;
use crate::launch::private_record;
use crate::trees::{by_entry, git_command};

/// What the file is called. It lies in a folder of its own.
pub(super) const NAMES: &str = "names";

/// How git begins the entry of a regular file when it lists a commit. A link and a repository
/// within the repository have other modes.
const REGULAR: &[u8] = b"100";

/// The names of the regular files of a commit, in a file that is gone with this.
pub(crate) struct FileList {
    /// The folder of the file, which holds nothing else: a program may be let into a folder only as
    /// a whole.
    folder: EmptyPlace,
}

impl FileList {
    /// Lists `commit`, which the repository of `tree` has, in a new folder below `records`.
    ///
    /// # Errors
    /// [`CaptureError`] when git does not name the files by the `deadline`, or they cannot be
    /// written down.
    pub(crate) fn new(
        tree: &Path,
        commit: &CommitSha,
        records: &Path,
        deadline: Instant,
        stop: &AtomicBool,
    ) -> Result<Self, CaptureError> {
        let folder = EmptyPlace::make(records, "files")?;
        let list = Self { folder };
        list_files(tree, commit, &list.path(), deadline, stop)?;
        Ok(list)
    }

    /// Where it is.
    pub(crate) fn path(&self) -> PathBuf {
        self.folder.path().join(NAMES)
    }
}

/// Writes the names of the regular files of `commit`, which the repository of `tree` has, into the file
/// `to`. Each name is the path from the top of the work as git has it, and a byte of zero ends it.
///
/// # Errors
/// [`CaptureError`] when git does not name the files by the `deadline`, or they cannot be written down.
pub(crate) fn list_files(
    tree: &Path,
    commit: &CommitSha,
    to: &Path,
    deadline: Instant,
    stop: &AtomicBool,
) -> Result<(), CaptureError> {
    let mut names = BufWriter::new(private_record(to)?);
    let mut command = git_command(tree);
    command
        .args(["ls-tree", "-r", "-z", "--full-tree", commit.as_str()])
        // The names are those of the commit itself, whatever the repository has in its place, and git goes
        // to no remote for what a partial clone lacks.
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1");
    let take = by_entry(|entry| {
        let path = entry.splitn(2, |byte| *byte == b'\t').nth(1);
        if let Some(path) = path.filter(|_| entry.starts_with(REGULAR)) {
            names.write_all(path)?;
            names.write_all(&[0])?;
        }
        Ok(())
    });
    let listed = capture_into(command, None, deadline, stop, take);
    let (status, _) = listed.map_err(|failure| failure.error)?;
    if !status.success() {
        return Err(io::Error::other("git did not name the files of the commit").into());
    }
    names.flush()?;
    Ok(())
}

#[cfg(test)]
#[path = "file_list_tests.rs"]
mod tests;
