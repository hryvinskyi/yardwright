//! The turn to change how runs work here, which one process of this machine has at a time.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::Duration;

use super::super::lock::{release, take_within};

/// The file by which processes take turns. It lies beside the settings.
const LOCK: &str = "run.toml.lock";

/// How long a process waits for another one that changes them, which takes a moment.
const PATIENCE: Duration = Duration::from_secs(2);

/// Had until it is dropped.
pub(super) struct Turn(File);

impl Turn {
    /// The turn to change the file `settings`.
    ///
    /// # Errors
    /// The lock cannot be made, or another process has the turn for too long.
    pub(super) fn to_change(settings: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(settings.with_file_name(LOCK))?;
        if take_within(&file, PATIENCE)? {
            Ok(Self(file))
        } else {
            Err(io::Error::other("another process changes run.toml"))
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        release(&self.0);
    }
}
