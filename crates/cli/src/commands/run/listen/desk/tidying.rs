//! What the programs of old runs printed, deleted once a day.

use std::time::{Duration, Instant};

use super::super::super::work::printed::delete_old;
use super::super::runs::{Runs, written};

/// How long after the old outputs were looked for they are looked for again.
const TIDIES_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);

/// When the old outputs were looked for last.
#[derive(Debug, Default)]
pub(super) struct Tidying {
    tidied: Option<Instant>,
}

impl Tidying {
    /// Deletes once a day what the programs printed of runs that were over long ago.
    pub fn look(&mut self, runs: &Runs) {
        if self.tidied.is_some_and(|at| at.elapsed() < TIDIES_AGAIN) {
            return;
        }
        self.tidied = Some(Instant::now());
        for journal in runs.all() {
            if let Some(record) = written(&journal) {
                delete_old(&journal, &record);
            }
        }
    }
}
