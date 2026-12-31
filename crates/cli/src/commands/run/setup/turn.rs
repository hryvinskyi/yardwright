//! The turn at the run settings, which one process of this machine has at a time. Whoever changes them
//! looks for the runs in the way during its turn, and a run that begins is written down during its own,
//! so that one of the two always finds the other.

use std::fmt::{self, Display, Formatter};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::Duration;

use crate::commands::lock::{release, take_within};

/// The file by which processes take turns. It lies beside the settings.
const LOCK: &str = "run.toml.lock";

/// How long a process waits for another one that has the turn, which needs it for a moment.
const PATIENCE: Duration = Duration::from_secs(2);

/// Had until it is dropped.
pub(in super::super) struct SettingsTurn(File);

/// Why a process does not have the turn.
#[derive(Debug)]
pub(in super::super) enum NoTurn {
    /// Another process has it for too long.
    Taken,
    /// The lock cannot be made, or the disk knows no locks.
    Unusable(io::Error),
}

impl Display for NoTurn {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Taken => {
                f.write_str("another process changes the run settings or begins a run by them")
            }
            Self::Unusable(error) => {
                write!(f, "{LOCK} beside the run settings cannot be used: {error}")
            }
        }
    }
}

impl SettingsTurn {
    /// The turn to change the file `settings`.
    ///
    /// # Errors
    /// [`NoTurn`] when another process has it, and when nobody can.
    pub(super) fn to_change(settings: &Path) -> Result<Self, NoTurn> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(settings.with_file_name(LOCK))
            .map_err(NoTurn::Unusable)?;
        if take_within(&file, PATIENCE).map_err(NoTurn::Unusable)? {
            Ok(Self(file))
        } else {
            Err(NoTurn::Taken)
        }
    }

    /// The turn to begin a run by the file `settings`. There is none where the lock cannot be used: what
    /// keeps this process from it keeps those from it that change the file, and they change nothing
    /// without the turn.
    ///
    /// # Errors
    /// [`NoTurn::Taken`] when another process has it.
    pub(in super::super) fn to_begin(settings: &Path) -> Result<Option<Self>, NoTurn> {
        match Self::to_change(settings) {
            Ok(turn) => Ok(Some(turn)),
            Err(NoTurn::Unusable(error)) => {
                tracing::debug!(%error, "a run begins without the turn at the run settings");
                Ok(None)
            }
            Err(NoTurn::Taken) => Err(NoTurn::Taken),
        }
    }
}

impl Drop for SettingsTurn {
    fn drop(&mut self) {
        release(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_run_begins_without_the_turn_where_no_change_can_have_it_either() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("run.toml");
        // Stands for whatever keeps the lock from being used, such as a disk that knows none.
        fs::create_dir(settings.with_file_name(LOCK)).unwrap();
        assert!(SettingsTurn::to_change(&settings).is_err());
        assert!(matches!(SettingsTurn::to_begin(&settings), Ok(None)));
    }
}
