//! The files of the pictures on this machine.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use time::OffsetDateTime;

use yw_domain::run::view::ViewName;

use super::Side;
use crate::outputs::Outputs;
use crate::private_files::PrivateFiles;

/// Where the pictures are beside the directory of a run's records.
const FOLDER: &str = "views";

/// The folder of a run's pictures: one file for each view and side.
#[derive(Debug, Clone)]
pub struct ViewFiles {
    files: PrivateFiles,
}

impl ViewFiles {
    /// The pictures kept beside `records`, the directory of a run's records.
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

    /// The file of the picture of `view` on `side`, no link on the way to it; none when it is not on
    /// this machine.
    pub fn file(&self, view: &ViewName, side: Side) -> Option<PathBuf> {
        let name = file_name(view, side);
        self.files.size(&name)?;
        Some(self.folder().ok()?.join(name))
    }

    /// Keeps `content` as the picture of `view` on `side`, in the place of an earlier one. The file
    /// appears whole or not at all, and only its owner can read it.
    ///
    /// # Errors
    /// An [`io::Error`] when the folder or the file cannot be written.
    pub(crate) fn put(&self, view: &ViewName, side: Side, content: &[u8]) -> io::Result<()> {
        self.files.put(&file_name(view, side), content)
    }

    /// Removes the picture of `view` on `side`; one that is not there is no failure.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be removed.
    pub(crate) fn take_out(&self, view: &ViewName, side: Side) -> io::Result<()> {
        self.files.take_out(&file_name(view, side))
    }

    /// Removes every picture; none left is no failure.
    ///
    /// # Errors
    /// An [`io::Error`] when they cannot be removed; it can be tried again.
    pub(crate) fn remove(&self) -> io::Result<()> {
        self.files.remove()
    }

    /// Deletes the pictures beside `records` once none of the run's programs began or ended for as long
    /// as `kept`, also when what these printed is deleted already. Where no list says when that
    /// was, the age of the pictures themselves counts.
    ///
    /// # Errors
    /// The list of the programs cannot be read, or the pictures cannot be removed.
    pub fn delete_old(records: &Path, kept: Duration, now: OffsetDateTime) -> io::Result<()> {
        let pictures = Self::beside(records);
        let folder = match fs::metadata(pictures.configured()) {
            Ok(folder) => folder,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let last = match Outputs::of(records).last_moment()? {
            Some(last) => last,
            None => folder.modified()?.into(),
        };
        if now - last < kept {
            return Ok(());
        }
        pictures.remove()
    }
}

fn file_name(view: &ViewName, side: Side) -> String {
    format!("{view}-{}.png", side.word())
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
