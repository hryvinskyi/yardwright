//! Where a run stands and what it did, told to the server by the process at its work: from a thread
//! of its own, so that the run never waits for the server, and until the server has the latest.

use std::io;
use std::time::Duration;

use super::journal::Journal;
use super::journal::driving::Driving;
use crate::context::Connection;

mod changes;
mod content;
mod teller;

pub(super) use content::is_due;
use teller::Teller;

/// How long the end of a run's work waits for the server to hear the last report.
pub(super) const LAST_WORD: Duration = Duration::from_secs(10);

/// How long a process that only settles a run may hold it: the last report, and some time to tell the
/// server how its pull request ended.
pub(super) const SETTLING: Duration = LAST_WORD.saturating_add(Duration::from_secs(5));

/// The hold on a run's work, during which the server is told where the run stands. The last report
/// is sent before the run is free for another process, which numbers its own after it.
pub(super) struct ReportedWork {
    // Dropped in this order.
    teller: Option<Teller>,
    _driving: Driving,
}

impl ReportedWork {
    /// Tells the server of the run while `driving` is held. A run whose reports cannot be sent at
    /// all goes on without them.
    pub(super) fn new(connection: &Connection, journal: &Journal, driving: Driving) -> Self {
        let teller = Teller::start(connection, journal)
            .inspect_err(|error| tracing::debug!(error = %error, "the run is not reported"))
            .ok();
        Self {
            teller,
            _driving: driving,
        }
    }

    /// The hold for this process, as [`Journal::drive`] gives it.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub(super) fn take(connection: &Connection, journal: &Journal) -> io::Result<Option<Self>> {
        Ok(journal
            .drive()?
            .map(|driving| Self::new(connection, journal, driving)))
    }

    /// The hold for this process, as [`Journal::drive_within`] gives it: another process that only
    /// tells the server of the run is waited for.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub(super) async fn take_in_turn(
        connection: &Connection,
        journal: &Journal,
    ) -> io::Result<Option<Self>> {
        let driving = journal.drive_within(SETTLING).await?;
        Ok(driving.map(|driving| Self::new(connection, journal, driving)))
    }

    /// Frees the run once the server heard the last report, or `patience` is over. What is left of
    /// it for the reports of other runs: none when the server takes no reports from here.
    pub(super) fn finish(mut self, patience: Duration) -> Duration {
        self.teller
            .take()
            .map_or(patience, |mut teller| teller.finish(patience))
    }
}
