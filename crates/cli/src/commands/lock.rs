//! The locks a process holds by a file: waiting for one, and letting it go.

use std::fs::{File, TryLockError};
use std::io;
use std::time::{Duration, Instant};

/// How long after a look at whether a lock is free the next one is.
const AGAIN: Duration = Duration::from_millis(20);

/// Takes the lock of `file` once no other process has it. Whether that was before `patience` was over.
///
/// # Errors
/// The file cannot be locked.
pub(super) fn take_within(file: &File, patience: Duration) -> io::Result<bool> {
    let from = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(true),
            Err(TryLockError::WouldBlock) if from.elapsed() < patience => {
                std::thread::sleep(AGAIN);
            }
            Err(TryLockError::WouldBlock) => return Ok(false),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

/// Lets a lock go. Closing its file is not enough: a program that is being started has it open until
/// it begins.
pub(super) fn release(file: &File) {
    if let Err(error) = file.unlock() {
        tracing::debug!(%error, "a lock could not be let go");
    }
}

/// Lets go of a lock whose file names the process that has it.
pub(super) fn release_named(file: &File) {
    if let Err(error) = file.set_len(0) {
        tracing::debug!(%error, "a lock still names the process that had it");
    }
    release(file);
}
