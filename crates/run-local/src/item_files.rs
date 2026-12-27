//! The files of a run's item on this machine: copies beside the run's records and outside its tree,
//! so that no commit takes them. Whoever holds the folder may read them and is kept from changing
//! them by mistake.

use std::io;
use std::path::{Path, PathBuf};

use crate::private_files::PrivateFiles;

/// Where the copies are in the folder of a run's records.
const FOLDER: &str = "item-files";

/// The folder of a run's copies.
#[derive(Debug, Clone)]
pub struct ItemFiles {
    files: PrivateFiles,
}

impl ItemFiles {
    /// The copies kept beside `records`, the folder of a run's records.
    pub fn beside(records: &Path) -> Self {
        Self {
            files: PrivateFiles::at(records.with_file_name(FOLDER)),
        }
    }

    /// The folder by the path it is configured at, whether it is there or not and links on the way or
    /// not.
    pub(crate) fn configured(&self) -> &Path {
        self.files.configured()
    }

    /// The folder by the path a program started elsewhere finds it at, no link on the way.
    ///
    /// # Errors
    /// An [`io::Error`] when it is not there.
    pub fn folder(&self) -> io::Result<PathBuf> {
        self.files.folder()
    }

    /// Whether the copy `name` is there, `size` bytes long.
    pub fn has(&self, name: &str, size: u64) -> bool {
        self.files.size(name) == Some(size)
    }

    /// Writes the copy `name`, which appears whole or not at all and can only be read then.
    ///
    /// # Errors
    /// An [`io::Error`] when the folder or the copy cannot be written.
    pub fn put(&self, name: &str, content: &[u8]) -> io::Result<()> {
        self.files.put(name, content)
    }

    /// Removes the copy `name`; one that is not there is no failure.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be removed; it can be tried again.
    pub fn take_out(&self, name: &str) -> io::Result<()> {
        self.files.take_out(name)
    }

    /// Removes every copy; none left is no failure.
    ///
    /// # Errors
    /// An [`io::Error`] when they cannot be removed; it can be tried again.
    pub fn remove(&self) -> io::Result<()> {
        self.files.remove()
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;
    use crate::private_files::UNFINISHED;

    #[test]
    fn copies_can_only_be_read_and_go_together() {
        let run = tempfile::tempdir().unwrap();
        let files = ItemFiles::beside(&run.path().join("records"));
        files.remove().unwrap();
        assert!(!files.has("3-steps.txt", 16));

        files.put("3-steps.txt", b"Open the refund.").unwrap();
        files.put("4-steps.txt", b"Pay it.").unwrap();
        let folder = files.folder().unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o500);
        assert_eq!(mode(&folder.join("3-steps.txt")), 0o400);
        assert_eq!(fs::read(folder.join("4-steps.txt")).unwrap(), b"Pay it.");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        assert!(files.has("3-steps.txt", 16));
        assert!(
            !files.has("3-steps.txt", 17),
            "a copy of another length is not the file"
        );

        files.remove().unwrap();
        assert!(!folder.exists());
        assert!(run.path().exists());
    }

    #[test]
    fn one_copy_is_taken_out_and_the_others_can_still_only_be_read() {
        let run = tempfile::tempdir().unwrap();
        let files = ItemFiles::beside(&run.path().join("records"));
        files.take_out("3-steps.txt").unwrap();
        files.put("3-steps.txt", b"Open the refund.").unwrap();
        files.put("4-steps.txt", b"Pay it.").unwrap();

        files.take_out("3-steps.txt").unwrap();
        files.take_out("3-steps.txt").unwrap();
        assert!(!files.has("3-steps.txt", 16));
        assert!(files.has("4-steps.txt", 7));
        let folder = fs::metadata(files.folder().unwrap()).unwrap();
        assert_eq!(folder.permissions().mode() & 0o777, 0o500);
    }

    #[test]
    fn a_copy_that_broke_off_is_none_and_is_written_again() {
        let run = tempfile::tempdir().unwrap();
        let files = ItemFiles::beside(&run.path().join("records"));
        files.put("3-steps.txt", b"Open the refund.").unwrap();
        let folder = files.folder().unwrap();
        fs::set_permissions(&folder, Permissions::from_mode(0o700)).unwrap();
        fs::write(folder.join(UNFINISHED), "Pay").unwrap();

        files.put("4-steps.txt", b"Pay it.").unwrap();
        assert_eq!(fs::read(folder.join("4-steps.txt")).unwrap(), b"Pay it.");
        assert!(!folder.join(UNFINISHED).exists());
    }
}
