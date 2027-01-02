//! What this machine keeps of the work of a command, in directories that only its user can read.

use std::fmt::{self, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use sha2::{Digest as _, Sha256};

use yw_client::private_file::{self, Principal};

use super::lock::release_named;

/// How many bytes of the digest of a place name what is kept of it.
const DIGITS: usize = 12;

/// Why nothing can be said of something that a record is kept of.
#[derive(Debug)]
pub(super) enum Unread {
    /// A newer yw may mean something else by it.
    Newer,
    /// It is not what yw wrote.
    Broken {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        why: String,
    },
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newer => f.write_str("it was written down by a newer yw"),
            Self::Broken { path, why } => write!(f, "{} cannot be read: {why}", path.display()),
        }
    }
}

/// The only part of a record that every version has in common.
#[derive(Deserialize)]
struct Shape {
    version: u32,
}

/// What the record in the file `path` says, which this yw writes by the rules of `version`; none
/// when there is no such file.
pub(super) fn read<T: DeserializeOwned>(
    path: &Path,
    version: u32,
    principal: &Principal,
) -> Option<Result<T, Unread>> {
    let broken = |why: String| Unread::Broken {
        path: path.to_owned(),
        why,
    };
    let text = match private_file::read(path, principal) {
        Ok(text) => text?,
        Err(error) => return Some(Err(broken(error.to_string()))),
    };
    let shape: Result<Shape, _> = serde_json::from_str(&text);
    Some(match shape {
        Ok(shape) if shape.version > version => Err(Unread::Newer),
        Ok(_) => serde_json::from_str(&text).map_err(|error| broken(error.to_string())),
        Err(error) => Err(broken(error.to_string())),
    })
}

/// Holds that no other process works with what is kept in a directory, until it is dropped.
pub(super) struct Alone(File);

impl Alone {
    /// The name of the file in the directory that is locked.
    pub(super) const LOCK: &str = "lock";

    /// How often the lock is tried for, and what is waited in between: whoever only looks whether
    /// it is held has it for a moment.
    const TRIES: usize = 5;
    const PAUSE: Duration = Duration::from_millis(20);

    /// Has this process be the only one in `dir`, which is made if it is not there; none when
    /// another one is. The lock names it from then on.
    ///
    /// # Errors
    /// Nothing can be written there.
    pub(super) fn in_dir(dir: &Path) -> io::Result<Option<Self>> {
        Self::within(dir, Self::TRIES)
    }

    fn within(dir: &Path, tries: usize) -> io::Result<Option<Self>> {
        private_dir(dir)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(dir.join(Self::LOCK))?;
        for _ in 0..tries {
            match file.try_lock() {
                Ok(()) => {
                    file.set_len(0)?;
                    writeln!(file, "{}", process::id())?;
                    return Ok(Some(Self(file)));
                }
                Err(fs::TryLockError::WouldBlock) => thread::sleep(Self::PAUSE),
                Err(fs::TryLockError::Error(error)) => return Err(error),
            }
        }
        Ok(None)
    }

    /// Whether a process is the only one in `dir` now. Nothing is made there to find out.
    pub(super) fn is_held(dir: &Path) -> bool {
        let lock = File::open(dir.join(Self::LOCK));
        lock.is_ok_and(|lock| matches!(lock.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))
    }

    /// The id of the process that is the only one in `dir` now; none when no process is, and for the
    /// moment until it has named itself.
    pub(super) fn holder(dir: &Path) -> Option<i32> {
        if !Self::is_held(dir) {
            return None;
        }
        let named = fs::read_to_string(dir.join(Self::LOCK)).ok()?;
        named.trim().parse().ok().filter(|process| *process > 0)
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        release_named(&self.0);
    }
}

/// What names the directory of all that is kept of `place`.
pub(super) fn key_of(place: &Path) -> String {
    let digest = Sha256::digest(place.as_os_str().as_bytes());
    let digits = digest.iter().take(DIGITS);
    digits.fold(String::new(), |mut key, one| {
        let _ = write!(key, "{one:02x}");
        key
    })
}

/// Makes the directory `dir`, and those above it, for this user alone.
///
/// # Errors
/// What the system says.
pub(super) fn private_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

/// Deletes the directory `dir`, if it is there.
///
/// # Errors
/// Something in it cannot be deleted.
pub(super) fn clear(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// Deletes the directory `dir`, the file `record` in it last: as long as that is there, the rest
/// can be named and deleted. The lock stays as long, so that nobody else begins in what is left.
///
/// # Errors
/// Something cannot be deleted.
pub(super) fn remove_with_last(dir: &Path, record: &str) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == record || name == Alone::LOCK {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    fs::remove_dir_all(dir)
}

/// How many bytes the files in `dir` have, as far as they can be read.
pub(super) fn size_of(dir: &Path) -> u64 {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => size_of(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
