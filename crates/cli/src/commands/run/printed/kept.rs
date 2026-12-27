//! How long what a run left on this machine is kept: what its programs printed, and the pictures of
//! its views.

use std::time::Duration;

use time::OffsetDateTime;

use yw_run_local::{Outputs, ViewFiles};

use super::super::super::journal::Journal;
use super::super::super::journal::record::Record;

/// How long what the programs of a run printed is kept once the run is over, and its pictures.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Deletes what the programs printed of a run that was over long ago, and the pictures of its views.
pub(in crate::commands::run) fn delete_old(journal: &Journal, record: &Record) {
    if !record.progress.run.state().plain().is_over() {
        return;
    }
    let (records, now) = (journal.records(), OffsetDateTime::now_utc());
    if let Err(error) = Outputs::of(&records).delete_after(KEPT, now) {
        tracing::debug!(%error, "the old outputs of a run could not be deleted");
    }
    if let Err(error) = ViewFiles::delete_old(&records, KEPT, now) {
        tracing::debug!(%error, "the old pictures of a run could not be deleted");
    }
}
