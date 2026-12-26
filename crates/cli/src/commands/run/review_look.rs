//! Whose turn it is to look at the pull request of a run that waits for its review.

use std::fs::{File, TryLockError};
use std::io;

use super::Journal;
use crate::commands::run::lock::release;

const LOCK: &str = "review.lock";

/// The turn to look, until it is dropped. It is apart from the hold on the run's work: a look takes as
/// long as the forge does, and whoever goes on with the run does not wait for it.
#[derive(Debug)]
pub struct Looking(File);

impl Drop for Looking {
    fn drop(&mut self) {
        release(&self.0);
    }
}

impl Journal {
    /// The turn to look at the run's pull request; none while another process looks at it, and while one
    /// does the run's work, which nobody else could settle then.
    ///
    /// # Errors
    /// The turn's file cannot be opened or locked.
    pub fn look(&self) -> io::Result<Option<Looking>> {
        if self.driver().is_some() {
            return Ok(None);
        }
        let file = self.lock_file(LOCK)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Looking(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}
