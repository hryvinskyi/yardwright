//! What a run's directory keeps of the tree that is opened for the run's member: `opened.json`, and the
//! hold of the one process that makes, prepares or removes it.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use yw_client::private_file;
use yw_domain::commit::CommitSha;

use super::super::lock::release;
use super::Journal;

const OPENED: &str = "opened.json";
const LOCK: &str = "opened.lock";

/// How long after a look at who has the tree the next one is.
const AGAIN: Duration = Duration::from_millis(20);

/// The tree opened for a run's member, as it is written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    /// Where it is.
    pub path: PathBuf,
    /// The commit it was opened at.
    pub at: CommitSha,
    /// How far it is.
    pub stage: OpenedStage,
    /// Why it is not ready or not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// What became of its removal, when that was asked last and the tree is there still.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal: Option<Removal>,
}

impl Opened {
    /// Whether a process has the tree in hand, unless it was cut off.
    pub fn is_worked_on(&self) -> bool {
        matches!(self.stage, OpenedStage::Making | OpenedStage::Preparing)
            || self.removal == Some(Removal::Begun)
    }
}

/// How far the removal of an opened tree is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Removal {
    /// Git removes it.
    Begun,
    /// It failed, for this reason.
    Failed(String),
}

/// How far a tree is that is opened for a run's member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenedStage {
    /// Git makes it. Nobody works in it yet.
    Making,
    /// The project's own commands prepare it.
    Preparing,
    /// It is there, and what prepares it did not succeed.
    Unready,
    /// It is there and prepared.
    Ready,
    /// It could not be made.
    Failed,
}

/// The hold on the opened tree of a run.
#[derive(Debug)]
pub struct OpenedHold(File);

impl Drop for OpenedHold {
    fn drop(&mut self) {
        release(&self.0);
    }
}

impl Journal {
    /// The tree that is opened for the run's member; none when none is, or that cannot be read.
    pub fn opened(&self) -> Option<Opened> {
        let text = private_file::read(&self.dir.join(OPENED), &self.principal).ok()??;
        serde_json::from_str(&text).ok()
    }

    /// Writes down what [`Journal::opened`] answers from now on.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be written.
    pub fn write_opened(&self, opened: Option<&Opened>) -> io::Result<()> {
        match opened {
            Some(opened) => self.write_private(OPENED, opened),
            None => match fs::remove_file(self.dir.join(OPENED)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                Ok(()) | Err(_) => Ok(()),
            },
        }
    }

    /// The hold on that tree; none when another process still has it once `patience` is over. One that
    /// only looks who has it is soon done.
    ///
    /// # Errors
    /// The hold's file cannot be opened.
    pub fn hold_opened(&self, patience: Duration) -> io::Result<Option<OpenedHold>> {
        let from = Instant::now();
        let file = self.lock_file(LOCK)?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(OpenedHold(file))),
                Err(TryLockError::WouldBlock) if from.elapsed() < patience => {
                    std::thread::sleep(AGAIN);
                }
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
    }

    /// The hold on that tree, once no other process has it.
    ///
    /// # Errors
    /// The hold's file cannot be opened or waited for.
    pub fn hold_opened_in_turn(&self) -> io::Result<OpenedHold> {
        let file = self.lock_file(LOCK)?;
        file.lock()?;
        Ok(OpenedHold(file))
    }

    /// Whether a process has that tree in hand.
    pub fn is_opened_held(&self) -> bool {
        self.dir.join(LOCK).exists() && matches!(self.hold_opened(Duration::ZERO), Ok(None))
    }
}
