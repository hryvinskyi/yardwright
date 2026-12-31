//! The locks by which the `yw` processes of one machine keep out of each other's way at a pool of
//! worktrees. A lock is an empty file with the operating system's lock on it, so a process that ends lets
//! go of what it had.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use same_file::Handle;
use tokio::time::sleep;

/// How often a lock held by another run is tried again.
const LOCK_POLL: Duration = Duration::from_millis(100);

/// The lock file at `path`, made when it is not there, and not locked yet.
pub fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

/// The `lock`, taken; `None` when another still holds it after `patience`.
///
/// # Errors
/// The file system's failure.
pub async fn locked(lock: File, patience: Duration) -> io::Result<Option<File>> {
    let started = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Some(lock)),
            Err(TryLockError::WouldBlock) => {
                let Some(left) = patience.checked_sub(started.elapsed()) else {
                    return Ok(None);
                };
                if left.is_zero() {
                    return Ok(None);
                }
                sleep(left.min(LOCK_POLL)).await;
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

/// The turn of one who shares a lock file with others, until it is dropped. The file goes with it, so
/// that none is left for everybody who ever had a turn.
#[derive(Debug)]
pub struct Turn {
    path: PathBuf,
    _lock: Handle,
}

impl Turn {
    /// The turn by the lock file at `path`; `None` when another still has it after `patience`.
    ///
    /// # Errors
    /// The file system's failure.
    pub async fn wait(path: PathBuf, patience: Duration) -> io::Result<Option<Self>> {
        let started = Instant::now();
        loop {
            let left = patience.saturating_sub(started.elapsed());
            let Some(lock) = locked(open(&path)?, left).await? else {
                return Ok(None);
            };
            let lock = Handle::from_file(lock)?;
            // The one before took the file away: whoever comes next would lock another one.
            if is_at(&lock, &path)? {
                return Ok(Some(Self { path, _lock: lock }));
            }
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.path) {
            tracing::debug!(error = %error, "the lock file of a turn could not be removed");
        }
    }
}

fn is_at(file: &Handle, path: &Path) -> io::Result<bool> {
    match Handle::from_path(path) {
        Ok(there) => Ok(there == *file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_who_waited_has_the_turn_alone_and_no_file_is_left_after_the_last() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("turn.lock");
        let at_once = || Turn::wait(path.clone(), Duration::ZERO);
        let first = at_once().await.unwrap().unwrap();
        assert!(at_once().await.unwrap().is_none());

        let waiting = Turn::wait(path.clone(), Duration::from_secs(20));
        let ends = async {
            sleep(LOCK_POLL * 2).await;
            drop(first);
        };
        let (second, ()) = tokio::join!(waiting, ends);
        let second = second.unwrap().unwrap();
        assert!(at_once().await.unwrap().is_none());

        drop(second);
        assert!(!path.exists());
    }
}
