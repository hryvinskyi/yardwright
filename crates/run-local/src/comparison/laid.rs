//! The files of a folder, laid over those of a tree.
//!
//! An agent may have written the tree: a link that stands in the way there would lead out of it. So
//! what stands in the way is removed, and nothing is written through a link.

use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use yw_domain::run::copied::is_gits_own;

/// Why a folder is not laid over a tree.
#[derive(Debug, Error)]
pub enum NotLaid {
    /// What it holds is none that a tree gets.
    #[error("{} is {why}, and only files and folders are laid over a tree", at.display())]
    Unfit {
        /// The file.
        at: PathBuf,
        /// What it is.
        why: &'static str,
    },
    /// It cannot be read.
    #[error("{} could not be read: {error}", at.display())]
    Unread {
        /// What cannot be read.
        at: PathBuf,
        /// What the system said.
        #[source]
        error: io::Error,
    },
    /// The tree does not take it.
    #[error("{} could not be written: {error}", at.display())]
    Unwritten {
        /// The place in the tree.
        at: PathBuf,
        /// What the system said.
        #[source]
        error: io::Error,
    },
}

/// What a folder holds, by the paths from there.
pub(super) struct Held {
    /// The folders, each after the one it lies in. The first is the folder itself.
    pub(super) folders: Vec<PathBuf>,
    /// The files.
    pub(super) files: Vec<PathBuf>,
}

impl Held {
    /// What `folder` holds.
    ///
    /// # Errors
    /// [`NotLaid`] naming the first thing in it that no tree gets.
    pub(super) fn of(folder: &Path) -> Result<Self, NotLaid> {
        let mut files = Vec::new();
        let mut folders = vec![PathBuf::new()];
        let mut seen = 0;
        while let Some(within) = folders.get(seen).cloned() {
            seen += 1;
            let place = folder.join(&within);
            let unread = |error| NotLaid::Unread {
                at: place.clone(),
                error,
            };
            for entry in fs::read_dir(&place).map_err(unread)? {
                let entry = entry.map_err(unread)?;
                let path = within.join(entry.file_name());
                let standing = entry.metadata().map_err(unread)?;
                if let Some(why) = unfit(&path, &standing) {
                    let at = folder.join(&path);
                    return Err(NotLaid::Unfit { at, why });
                }
                if standing.is_dir() {
                    folders.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        Ok(Self { folders, files })
    }
}

/// Puts all that the `folder` holds where it stands in `tree`, in place of what is there. Nothing
/// else of the tree changes.
///
/// # Errors
/// [`NotLaid`] naming the first file that the tree did not get. A folder that holds something else
/// than files and folders is found before the first of them is laid.
pub(super) fn lay_over(tree: &Path, folder: &Path) -> Result<(), NotLaid> {
    let Held { folders, files } = Held::of(folder)?;
    // A folder is listed after the one it lies in, so what leads to it stands already.
    for within in folders.iter().skip(1) {
        let at = tree.join(within);
        stand_as_folder(&at).map_err(|error| NotLaid::Unwritten { at, error })?;
    }
    for path in files {
        let at = tree.join(&path);
        let laid = make_way(&at).and_then(|()| fs::copy(folder.join(&path), &at));
        laid.map_err(|error| NotLaid::Unwritten { at, error })?;
    }
    Ok(())
}

/// Why no tree gets what stands at `path`.
fn unfit(path: &Path, standing: &Metadata) -> Option<&'static str> {
    let name = path.file_name().map(|name| name.to_string_lossy());
    if name.is_some_and(|name| is_gits_own(&name)) {
        Some("git's own")
    } else if standing.is_symlink() {
        Some("a link")
    } else if standing.is_file() || standing.is_dir() {
        None
    } else {
        Some("neither a file nor a folder")
    }
}

/// Makes a folder of what stands `at` this place, unless it is one.
fn stand_as_folder(at: &Path) -> io::Result<()> {
    if fs::symlink_metadata(at).is_ok_and(|standing| standing.is_dir()) {
        return Ok(());
    }
    make_way(at)?;
    fs::create_dir(at)
}

/// Removes what stands `at` this place, and follows no link to do so.
pub(super) fn make_way(at: &Path) -> io::Result<()> {
    match fs::symlink_metadata(at) {
        Ok(standing) if standing.is_dir() => fs::remove_dir_all(at),
        Ok(_) => fs::remove_file(at),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
