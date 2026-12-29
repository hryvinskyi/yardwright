//! A folder of files beside a run's records and outside its tree, so that no commit takes them. Whoever
//! holds the folder may read them and is kept from changing them by mistake.

use std::collections::BTreeSet;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

/// What a file is called while it is written.
pub(crate) const UNFINISHED: &str = "unfinished";

/// The folder.
#[derive(Debug, Clone)]
pub(crate) struct PrivateFiles {
    folder: PathBuf,
}

impl PrivateFiles {
    /// The files in `folder`, which is made with the first of them.
    pub(crate) const fn at(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The folder by the path it is configured at, whether it is there or not and links on the way or
    /// not.
    pub(crate) fn configured(&self) -> &Path {
        &self.folder
    }

    /// The folder by the path a program started elsewhere finds it at, no link on the way.
    pub(crate) fn folder(&self) -> io::Result<PathBuf> {
        fs::canonicalize(&self.folder)
    }

    /// How many bytes the file `name` has; none when it is not there.
    pub(crate) fn size(&self, name: &str) -> Option<u64> {
        let file = fs::symlink_metadata(self.folder.join(name)).ok()?;
        file.is_file().then_some(file.len())
    }

    /// Writes the file `name`, which appears whole or not at all and can only be read then. It takes
    /// the place of an earlier one.
    pub(crate) fn put(&self, name: &str, content: &[u8]) -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.folder)?;
        fs::set_permissions(&self.folder, Permissions::from_mode(0o700))?;
        let unfinished = self.folder.join(UNFINISHED);
        if let Err(error) = fs::remove_file(&unfinished)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o400)
            .open(&unfinished)?;
        file.write_all(content)?;
        fs::rename(&unfinished, self.folder.join(name))?;
        fs::set_permissions(&self.folder, Permissions::from_mode(0o500))
    }

    /// Removes the file `name`; one that is not there is no failure.
    pub(crate) fn take_out(&self, name: impl AsRef<Path>) -> io::Result<()> {
        let taken =
            fs::set_permissions(&self.folder, Permissions::from_mode(0o700)).and_then(|()| {
                let taken = fs::remove_file(self.folder.join(name));
                fs::set_permissions(&self.folder, Permissions::from_mode(0o500))?;
                taken
            });
        unless_gone(taken)
    }

    /// Removes every file whose name is not among `names`, and the folder too when there are no names;
    /// none there is no failure.
    pub(crate) fn keep_only(&self, names: &BTreeSet<String>) -> io::Result<()> {
        if names.is_empty() {
            return self.remove();
        }
        let listed = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            listed => listed?,
        };
        // The folder is listed whole first: what a listing shows while files go is not said.
        let there: Vec<_> = listed
            .map(|file| Ok(file?.file_name()))
            .collect::<io::Result<_>>()?;
        for name in there {
            if !names.iter().any(|kept| name == **kept) {
                self.take_out(&name)?;
            }
        }
        Ok(())
    }

    /// Removes the folder with every file in it; none there is no failure.
    pub(crate) fn remove(&self) -> io::Result<()> {
        let removed = fs::set_permissions(&self.folder, Permissions::from_mode(0o700))
            .and_then(|()| fs::remove_dir_all(&self.folder));
        unless_gone(removed)
    }
}

/// What came of removing something; that it was not there is no failure.
fn unless_gone(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
