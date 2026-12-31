//! Files that lie outside the folders where work is done.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Component, Path, PathBuf};

use sha2::{Digest as _, Sha256};
use thiserror::Error;

/// The most links that are followed on one path: they can lead round in a circle.
const MOST_LINKS: usize = 40;

/// Folders where work is done. Nothing in them may judge or publish it.
#[derive(Debug, Clone, Default)]
pub struct Barred(Vec<Folder>);

/// A folder, by what tells it from others whatever path leads to it.
#[derive(Debug, Clone)]
struct Folder {
    path: PathBuf,
    device: u64,
    number: u64,
}

impl Folder {
    fn is(&self, other: &Metadata) -> bool {
        (self.device, self.number) == (other.dev(), other.ino())
    }
}

/// Why a file is not taken.
#[derive(Debug, Error)]
pub enum FileRefused {
    /// It is not there.
    #[error("{} is not there", .0.display())]
    NotThere(PathBuf),
    /// It is a folder or something else that is no file.
    #[error("{} is no regular file", .0.display())]
    NotAFile(PathBuf),
    /// It cannot be started.
    #[error("{} is not executable", .0.display())]
    NotExecutable(PathBuf),
    /// It lies where the work is done.
    #[error(
        "{} lies in {}, where the work is done: put it in a folder outside",
        file.display(),
        folder.display()
    )]
    WithTheWork {
        /// The file.
        file: PathBuf,
        /// The folder of the work.
        folder: PathBuf,
    },
    /// Its path leads through where the work is done, so the work can have it lead to another file.
    #[error(
        "{} leads through {}, where the work is done: name it by a path that stays outside",
        file.display(),
        folder.display()
    )]
    ByWayOfTheWork {
        /// The path.
        file: PathBuf,
        /// The folder of the work.
        folder: PathBuf,
    },
    /// It cannot be read.
    #[error("{} could not be read: {error}", file.display())]
    Unread {
        /// The file.
        file: PathBuf,
        /// What the system said.
        #[source]
        error: io::Error,
    },
}

/// A file outside, as it was when it was looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideFile {
    path: PathBuf,
    sha256: String,
}

impl Barred {
    /// These `folders`. One that is not there holds nothing and is left out.
    ///
    /// # Errors
    /// One cannot be looked at.
    pub fn of<P: AsRef<Path>>(folders: impl IntoIterator<Item = P>) -> io::Result<Self> {
        let mut barred = Vec::new();
        for folder in folders {
            let path = folder.as_ref();
            match fs::metadata(path) {
                Ok(found) => barred.push(Folder {
                    path: path.to_owned(),
                    device: found.dev(),
                    number: found.ino(),
                }),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(Self(barred))
    }

    /// The folder of these in which `real`, a path without links, lies, or which it is. Not all of the path
    /// has to be there.
    fn holding(&self, real: &Path) -> io::Result<Option<&Path>> {
        for above in real.ancestors() {
            let found = match fs::metadata(above) {
                Ok(found) => found,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if let Some(folder) = self.0.iter().find(|folder| folder.is(&found)) {
                return Ok(Some(&folder.path));
            }
        }
        Ok(None)
    }

    /// Whether a file at this full `path` lies in one of these folders, or would lie there once it is made.
    ///
    /// # Errors
    /// What is there of the path cannot be looked at.
    pub fn would_hold(&self, path: &Path) -> io::Result<bool> {
        let real = led_by(path, |_| ())?;
        Ok(self.holding(&real)?.is_some())
    }

    /// Whether the work can change neither the file at this full `path` nor which file the path leads to.
    ///
    /// # Errors
    /// [`FileRefused`] when it can, or that cannot be told.
    pub(crate) fn require_outside(&self, path: &Path) -> Result<(), FileRefused> {
        let unread = |error| FileRefused::Unread {
            file: path.to_owned(),
            error,
        };
        let mut passed = Vec::new();
        let real = led_by(path, |folder| passed.push(folder.to_owned())).map_err(unread)?;
        if let Some(folder) = self.holding(&real).map_err(unread)? {
            return Err(FileRefused::WithTheWork {
                folder: folder.to_owned(),
                file: real,
            });
        }
        for place in &passed {
            if let Some(folder) = self.holding(place).map_err(unread)? {
                return Err(FileRefused::ByWayOfTheWork {
                    folder: folder.to_owned(),
                    file: path.to_owned(),
                });
            }
        }
        Ok(())
    }

    /// The folders of a `path` in which programs may be looked for: those with a full path that are there,
    /// and of which the work can change neither what is in them nor which folder the path leads to.
    pub(crate) fn left_of(&self, path: &OsStr) -> OsString {
        let outside = |folder: &PathBuf| {
            folder.is_absolute() && folder.is_dir() && self.require_outside(folder).is_ok()
        };
        // What was one entry of a path can be one again.
        env::join_paths(env::split_paths(path).filter(outside)).unwrap_or_default()
    }
}

impl OutsideFile {
    /// The program at the full `path`, which neither lies in the `barred` folders nor is found by way of them.
    ///
    /// # Errors
    /// [`FileRefused`] when it is not there, is no program, or the work could change which one it is.
    pub fn program(path: &Path, barred: &Barred) -> Result<Self, FileRefused> {
        let (real, mut file) = opened(path, barred)?;
        let unread = |error| FileRefused::Unread {
            file: real.clone(),
            error,
        };
        if file.metadata().map_err(unread)?.permissions().mode() & 0o111 == 0 {
            return Err(FileRefused::NotExecutable(real));
        }
        let mut digest = Sha256::new();
        let mut buffer = [0; 8192];
        loop {
            match file.read(&mut buffer).map_err(unread)? {
                0 => break,
                count => digest.update(&buffer[..count]),
            }
        }
        Ok(Self {
            sha256: hexadecimal(&digest.finalize()),
            path: real,
        })
    }

    /// The file at the full `path`, which neither lies in the `barred` folders nor is found by way of them,
    /// with what is in it. Of one that is longer than `most` bytes, no more than one byte beyond them is
    /// read.
    pub(crate) fn with_text(
        path: &Path,
        barred: &Barred,
        most: usize,
    ) -> Result<(Self, Vec<u8>), FileRefused> {
        let (real, file) = opened(path, barred)?;
        let text = match beginning(file, most) {
            Ok(text) => text,
            Err(error) => return Err(FileRefused::Unread { file: real, error }),
        };
        let sha256 = sha256_of(&text);
        Ok((Self { path: real, sha256 }, text))
    }

    /// The folder that it lies in.
    pub(crate) fn folder(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("/"))
    }

    /// Its path, without links.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The SHA-256 of what is in it, in lowercase hexadecimal digits.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

/// Where the full `path` leads, as a path without links, once the folders on it that are not there are
/// made. Each folder in which a name is looked up on the way is told to `through`, those that only a link
/// leads to as well.
fn led_by(path: &Path, mut through: impl FnMut(&Path)) -> io::Result<PathBuf> {
    let mut real = PathBuf::new();
    let mut ahead = path.to_owned();
    let mut links = 0;
    loop {
        let mut parts = ahead.components();
        let Some(part) = parts.next() else {
            return Ok(real);
        };
        let beyond = parts.as_path().to_owned();
        ahead = match part {
            Component::Prefix(_) | Component::RootDir => {
                real = PathBuf::from(part.as_os_str());
                beyond
            }
            Component::CurDir => beyond,
            Component::ParentDir => {
                real.pop();
                beyond
            }
            Component::Normal(name) => {
                through(&real);
                let there = real.join(name);
                let is_link = match there.symlink_metadata() {
                    Ok(found) => found.is_symlink(),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => false,
                    Err(error) => return Err(error),
                };
                if is_link {
                    links += 1;
                    if links > MOST_LINKS {
                        return Err(io::Error::other("too many links lead on from it"));
                    }
                    there.read_link()?.join(beyond)
                } else {
                    real = there;
                    beyond
                }
            }
        };
    }
}

/// The regular file that the full `path` leads to, by its real path, when the work in the `barred` folders
/// can change neither the file nor which one it is.
fn opened(path: &Path, barred: &Barred) -> Result<(PathBuf, File), FileRefused> {
    let unread = |error: io::Error| {
        if error.kind() == io::ErrorKind::NotFound {
            FileRefused::NotThere(path.to_owned())
        } else {
            FileRefused::Unread {
                file: path.to_owned(),
                error,
            }
        }
    };
    let real = path.canonicalize().map_err(unread)?;
    barred.require_outside(path)?;
    // Asked before it is opened: opening a pipe waits for whoever writes to it.
    if !fs::metadata(&real).map_err(unread)?.is_file() {
        return Err(FileRefused::NotAFile(real));
    }
    let file = File::open(&real).map_err(unread)?;
    Ok((real, file))
}

/// What is in `file`: all of it, or `most` bytes and one more.
pub(crate) fn beginning(file: File, most: usize) -> io::Result<Vec<u8>> {
    let mut read = Vec::new();
    let most = u64::try_from(most).unwrap_or(u64::MAX);
    file.take(most.saturating_add(1)).read_to_end(&mut read)?;
    Ok(read)
}

/// The SHA-256 of the `bytes`, in lowercase hexadecimal digits.
pub(crate) fn sha256_of(bytes: &[u8]) -> String {
    hexadecimal(&Sha256::digest(bytes))
}

fn hexadecimal(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[path = "outside_tests.rs"]
mod tests;
