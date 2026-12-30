//! Files of the working tree, read so that a change during the work is noticed.

#[cfg(all(test, target_os = "macos"))]
#[path = "disk_tests.rs"]
mod tests;

use std::collections::HashMap;
use std::fs::{self, File, Metadata};
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::sync::{PoisonError, RwLock};

use yw_code_model::names::{Directory, RelativePath};

use super::limit;
use crate::error::{Error, Result};

/// A file of the working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OnDisk {
    /// A file, with a text that is another one whenever it may have changed, and its size.
    File { stamp: String, size: u64 },
    /// A link, a directory, or something that is reached through a link.
    Other,
    /// A file that may not be opened, or one in a directory that may not be entered.
    Closed,
}

/// The files of the working tree. What is known of the directories holds for as long as this does: a
/// file that was reached otherwise since then has another stamp, or is the same file.
pub(crate) struct Disk<'r> {
    root: &'r Path,
    directories: RwLock<HashMap<Directory, bool>>,
}

impl<'r> Disk<'r> {
    pub(crate) fn new(root: &'r Path) -> Self {
        Self {
            root,
            directories: RwLock::default(),
        }
    }

    /// What stands at a path; none when nothing does.
    pub(crate) fn look(&self, path: &RelativePath) -> Result<Option<OnDisk>> {
        match self.standing(path) {
            Err(Error::Io(error)) if error.kind() == ErrorKind::PermissionDenied => {
                Ok(Some(OnDisk::Closed))
            }
            told => told,
        }
    }

    fn standing(&self, path: &RelativePath) -> Result<Option<OnDisk>> {
        let absolute = self.root.join(path.as_str());
        let known = match fs::symlink_metadata(&absolute) {
            Ok(known) => known,
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        };
        if !known.is_file() || !self.is_own(path.directory())? {
            return Ok(Some(OnDisk::Other));
        }
        if !is_open_to_all(&known) {
            File::open(&absolute)?;
        }
        Ok(Some(OnDisk::File {
            stamp: stamp(&known, &absolute)?,
            size: known.len(),
        }))
    }

    /// The bytes of a file that had this stamp.
    pub(crate) fn read(&self, path: &RelativePath, stamped: &str) -> Result<Vec<u8>> {
        let Some(OnDisk::File { size, .. }) = self.look(path)? else {
            return Err(Error::Moved);
        };
        let absolute = self.root.join(path.as_str());
        let mut file = File::open(&absolute)?;
        let mut bytes = Vec::new();
        file.by_ref().take(size + 1).read_to_end(&mut bytes)?;
        // Asked of the file that is open, and after the last byte: with the stamp of the listing it is
        // the listed file, and nothing was written to it since.
        if u64::try_from(bytes.len()).ok() != Some(size)
            || stamp(&file.metadata()?, &absolute)? != stamped
        {
            return Err(Error::Moved);
        }
        Ok(bytes)
    }

    /// The first bytes of a file, at most as many.
    pub(crate) fn beginning(&self, path: &RelativePath, most: usize) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let file = File::open(self.root.join(path.as_str()))?;
        file.take(limit(most)).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Whether a directory is one of the working tree and not reached through a link. Its kind tells
    /// that and not its name: a disk may spell a name in another way than Git lists it.
    fn is_own(&self, directory: Directory) -> Result<bool> {
        let known = self.directories.read();
        let known = known.unwrap_or_else(PoisonError::into_inner);
        if let Some(own) = known.get(&directory) {
            return Ok(*own);
        }
        drop(known);
        let own = match directory.path() {
            Some(path) => {
                self.is_own(path.directory())?
                    && fs::symlink_metadata(self.root.join(path.as_str()))?.is_dir()
            }
            None => true,
        };
        let known = self.directories.write();
        known
            .unwrap_or_else(PoisonError::into_inner)
            .insert(directory, own);
        Ok(own)
    }
}

/// Whether everybody may read a file, so that it need not be opened to know it.
#[cfg(unix)]
fn is_open_to_all(known: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    known.permissions().mode() & 0o444 == 0o444
}

#[cfg(not(unix))]
fn is_open_to_all(_known: &Metadata) -> bool {
    false
}

/// The system changes the last of these with every write, whatever a program sets the time to.
#[cfg(unix)]
fn stamp(known: &Metadata, _absolute: &Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    Ok(format!(
        "{}:{}:{}:{}:{}:{}:{}",
        known.dev(),
        known.ino(),
        known.len(),
        known.mtime(),
        known.mtime_nsec(),
        known.ctime(),
        known.ctime_nsec()
    ))
}

#[cfg(not(unix))]
fn stamp(_known: &Metadata, absolute: &Path) -> Result<String> {
    use yw_code_model::digest::Digest;
    Ok(Digest::of(&fs::read(absolute)?).to_string())
}
