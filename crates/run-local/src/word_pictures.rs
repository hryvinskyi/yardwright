//! The pictures that go with what a person says to a run, on this machine: copies beside the run's
//! records and outside its tree, so that no commit takes them. Whoever holds the folder may read them
//! and is kept from changing them by mistake.

use std::io;
use std::path::{Path, PathBuf};

use yw_domain::run::words::WordPicture;

use crate::private_files::PrivateFiles;

/// Where the copies are in the folder of a run's records.
const FOLDER: &str = "word-pictures";

/// The folder of a run's copies.
#[derive(Debug, Clone)]
pub struct WordPictureFiles {
    files: PrivateFiles,
}

impl WordPictureFiles {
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

    /// Whether the whole copy of `picture` is there.
    pub fn has(&self, picture: &WordPicture) -> bool {
        self.files.size(&name_of(picture)) == Some(picture.size)
    }

    /// Where a program started elsewhere finds the copy of `picture`; none when it is not there whole.
    pub fn file(&self, picture: &WordPicture) -> Option<PathBuf> {
        let folder = self.has(picture).then(|| self.folder().ok()).flatten()?;
        Some(folder.join(name_of(picture)))
    }

    /// Writes the copy of `picture`, which appears whole or not at all and can only be read then.
    ///
    /// # Errors
    /// An [`io::Error`] when the folder or the copy cannot be written.
    pub fn put(&self, picture: &WordPicture, content: &[u8]) -> io::Result<()> {
        self.files.put(&name_of(picture), content)
    }

    /// Removes every copy that is of none of `pictures`, and the folder when none are named.
    ///
    /// # Errors
    /// An [`io::Error`] when one cannot be removed; it can be tried again.
    pub fn keep_only<'a>(
        &self,
        pictures: impl IntoIterator<Item = &'a WordPicture>,
    ) -> io::Result<()> {
        self.files
            .keep_only(&pictures.into_iter().map(name_of).collect())
    }

    /// Removes every copy; none left is no failure.
    ///
    /// # Errors
    /// An [`io::Error`] when they cannot be removed; it can be tried again.
    pub fn remove(&self) -> io::Result<()> {
        self.files.remove()
    }
}

/// What the copy of `picture` is called. Its key is no longer than a file system takes and differs
/// from every other also on a disk that takes `A` for `a`; what its person called it may do neither.
fn name_of(picture: &WordPicture) -> String {
    format!("{}.{}", picture.key.as_str(), picture.kind.as_str())
}
