//! What a run's directory keeps of the deletion of the run's work: `deletion.json`, what came of the last
//! one that a listener began, and the hold of the one process that deletes.

use std::fs::{self, File};
use std::io;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_client::private_file;
use yw_domain::commit::CommitSha;
use yw_domain::run::deletion::WorkDeletion;

use super::Journal;
use crate::commands::lock::{release, take_within};

const DELETION: &str = "deletion.json";
const LOCK: &str = "deletion.lock";

/// How long another process that has the hold is waited for: one that only looks who has it is gone at
/// once.
const PATIENCE: Duration = Duration::from_secs(1);

/// What came of a deletion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deletion {
    /// The commit whose loss the member agreed to; none when they agreed to lose nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreed: Option<CommitSha>,
    /// When it ended.
    #[serde(with = "time::serde::rfc3339")]
    pub ended_at: OffsetDateTime,
    /// How it ended.
    pub became: WorkDeletion,
    /// Why not all was cleaned up after the trees; none when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncleaned: Option<String>,
}

/// The hold on deleting the work of a run.
#[derive(Debug)]
pub struct DeletionHold(File);

impl Drop for DeletionHold {
    fn drop(&mut self) {
        release(&self.0);
    }
}

impl Journal {
    /// What came of the last deletion; none when nobody wrote that down, or it cannot be read.
    pub fn deletion(&self) -> Option<Deletion> {
        let text = private_file::read(&self.dir.join(DELETION), &self.principal).ok()??;
        serde_json::from_str(&text).ok()
    }

    /// Writes down what [`Journal::deletion`] answers from now on.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be written.
    pub fn write_deletion(&self, deletion: Option<&Deletion>) -> io::Result<()> {
        match deletion {
            Some(deletion) => self.write_private(DELETION, deletion),
            None => match fs::remove_file(self.dir.join(DELETION)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                Ok(()) | Err(_) => Ok(()),
            },
        }
    }

    /// The hold on deleting the run's work; none while another process has it.
    ///
    /// # Errors
    /// The hold's file cannot be opened.
    pub fn hold_deletion(&self) -> io::Result<Option<DeletionHold>> {
        self.hold_deletion_within(PATIENCE)
    }

    /// Whether a process deletes the run's work.
    pub fn is_being_deleted(&self) -> bool {
        self.dir.join(LOCK).exists()
            && matches!(self.hold_deletion_within(Duration::ZERO), Ok(None))
    }

    fn hold_deletion_within(&self, patience: Duration) -> io::Result<Option<DeletionHold>> {
        let file = self.lock_file(LOCK)?;
        Ok(take_within(&file, patience)?.then(|| DeletionHold(file)))
    }
}
