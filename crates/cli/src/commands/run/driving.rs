//! Who may work on a run at a time: the hold of the one process that drives or settles it.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::sync::Arc;
use std::time::{Duration, Instant};

use yw_domain::run::output::OutputStage;
use yw_run_local::Outputs;

use super::Journal;
use crate::commands::run::lock::release_named;
use crate::commands::run::steps::StepLog;

const DRIVER: &str = "driver";

/// How long after a look at who holds a run the next one is.
const AGAIN: Duration = Duration::from_millis(50);

/// The hold of the one process that does a run's work, kept until it is dropped.
#[derive(Debug)]
pub struct Driving {
    file: File,
    steps: Arc<StepLog>,
}

impl Drop for Driving {
    fn drop(&mut self) {
        self.steps.release();
        release_named(&self.file);
    }
}

impl Journal {
    /// The hold on doing the run's work, for this process; none while another process holds it.
    /// The process's id is written in it for `yw run stop` to find.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub fn drive(&self) -> io::Result<Option<Driving>> {
        self.lock(Some(std::process::id()))
    }

    /// The hold [`Journal::drive`] gives. A process that only settles the run, which says so to
    /// nobody and is soon done, is waited for until `patience` is over.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub async fn drive_within(&self, patience: Duration) -> io::Result<Option<Driving>> {
        self.lock_within(Some(std::process::id()), patience).await
    }

    /// The hold [`Journal::settle`] gives, waited for as [`Journal::drive_within`] waits.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub async fn settle_within(&self, patience: Duration) -> io::Result<Option<Driving>> {
        self.lock_within(None, patience).await
    }

    async fn lock_within(
        &self,
        driver: Option<u32>,
        patience: Duration,
    ) -> io::Result<Option<Driving>> {
        let from = Instant::now();
        loop {
            let driving = self.lock(driver)?;
            if driving.is_some() || self.driver().is_some() || from.elapsed() >= patience {
                return Ok(driving);
            }
            tokio::time::sleep(AGAIN).await;
        }
    }

    /// Locks settlement without advertising a driver that can receive a stop signal.
    pub fn settle(&self) -> io::Result<Option<Driving>> {
        self.lock(None)
    }

    fn lock(&self, driver: Option<u32>) -> io::Result<Option<Driving>> {
        let mut file = self.driver_file()?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        // A process that ended its work left nothing in it.
        let cut_off = file.metadata()?.len() > 0;
        file.set_len(0)?;
        if let Some(pid) = driver {
            writeln!(file, "{pid}")?;
            self.end_unseen(|stage| stage != OutputStage::Opening);
        }
        // Another process may have written the run since this one last did.
        self.written.send_replace(None);
        self.steps.hold(cut_off);
        Ok(Some(Driving {
            file,
            steps: Arc::clone(&self.steps),
        }))
    }

    /// Nobody saw the programs end that an earlier process left without an end at the stages `of`
    /// says. The process that has those stages in hand now notes it before it starts others.
    pub fn end_unseen(&self, of: impl Fn(OutputStage) -> bool) {
        if let Err(error) = Outputs::of(&self.records()).end_unseen(of) {
            tracing::debug!(%error, "the programs of an earlier process could not be ended");
        }
    }

    /// Whether a process is still at what was started at `stage`, of a run that one works on when
    /// `is_driven`.
    pub fn is_at_work(&self, stage: OutputStage, is_driven: bool) -> bool {
        match stage {
            OutputStage::Opening => self.is_opened_held(),
            OutputStage::Preparing
            | OutputStage::Implementing
            | OutputStage::Checking
            | OutputStage::Reviewing
            | OutputStage::Publishing => is_driven,
        }
    }

    /// The id of the process doing the run's work now; none when no process is.
    pub fn driver(&self) -> Option<u32> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.dir.join(DRIVER))
            .ok()?;
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => fs::read_to_string(self.dir.join(DRIVER))
                .ok()
                .and_then(|text| text.trim().parse().ok()),
            Ok(()) | Err(TryLockError::Error(_)) => None,
        }
    }

    fn driver_file(&self) -> io::Result<File> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .truncate(false)
            .open(self.dir.join(DRIVER))
    }
}

#[cfg(test)]
mod tests {
    use yw_client::private_file::Principal;
    use yw_run::RunKey;

    use super::*;

    #[tokio::test]
    async fn a_run_somebody_only_settles_is_waited_for_and_one_at_work_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let journal = || {
            let key = RunKey::parse("r-0123456789ab").unwrap();
            Journal::of(dir.path(), &key, Principal::from_env(&|_| None))
        };
        let long = Duration::from_secs(60);
        let settling = journal().settle().unwrap().unwrap();
        let settled = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            drop(settling);
        };
        let waiting = journal();
        let (driving, ()) = tokio::join!(waiting.drive_within(long), settled);
        let driving = driving.unwrap().unwrap();

        let from = Instant::now();
        assert!(journal().drive_within(long).await.unwrap().is_none());
        assert!(from.elapsed() < long);
        drop(driving);
    }

    /// A program that is being started has every open file of this process until it begins.
    #[test]
    fn a_run_let_go_is_free_at_once_though_a_program_being_started_has_its_file_open() {
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let driving = journal.drive().unwrap().unwrap();
        let _started = driving.file.try_clone().unwrap();
        drop(driving);
        assert!(journal.drive().unwrap().is_some());
    }
}
