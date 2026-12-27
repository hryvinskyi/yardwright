//! How the server hears of the runs that nobody is at: the listener tells of them, and tells again
//! after a while what was not heard.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use yw_run::RunKey;

use super::super::super::journal::Journal;
use super::super::super::report::ReportedWork;
use super::super::runs::Runs;
use crate::context::Connection;

/// How long after the server was told of a run it is told again, when it has not heard all of it.
const TELLS_AGAIN: Duration = Duration::from_secs(60);

/// When the server was last told of each run by this listener.
#[derive(Debug, Default)]
pub(super) struct Reports {
    told: BTreeMap<RunKey, Instant>,
}

impl Reports {
    /// Whether a run the server has not heard all of may be told of now.
    pub fn is_time_for(&self, run: &RunKey) -> bool {
        let told = self.told.get(run);
        told.is_none_or(|told| told.elapsed() >= TELLS_AGAIN)
    }

    /// Tells the server where a run that nobody is at stands and what it did, for `patience` at most.
    /// A process that takes the run on meanwhile waits for the end of this.
    pub async fn send(
        &mut self,
        run: &RunKey,
        runs: &Runs,
        connection: &Connection,
        patience: Duration,
    ) {
        self.told.insert(run.clone(), Instant::now());
        let journal: Journal = runs.journal(run);
        let telling = match journal.settle() {
            Ok(Some(held)) => ReportedWork::new(connection, &journal, held),
            Ok(None) => return,
            Err(error) => {
                tracing::debug!(%error, %run, "a run could not be held to tell of it");
                return;
            }
        };
        let telling = tokio::task::spawn_blocking(move || telling.finish(patience));
        if let Err(error) = telling.await {
            tracing::debug!(%error, %run, "the telling of a run ended early");
        }
    }
}
