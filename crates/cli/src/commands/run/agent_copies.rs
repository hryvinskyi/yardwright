//! What a run copied to this machine for its agents alone, the files of its item and the pictures of
//! its person's words: gone once the run is over.

use yw_run_local::{ItemFiles, WordPictureFiles};

use super::journal::Journal;
use super::journal::record::Record;

/// Removes the copies of a run that is over. Copies that cannot be removed now are removed when the
/// run is looked at the next time.
pub(super) fn clear(journal: &Journal, record: &Record) {
    if record.progress.run.state().is_open() {
        return;
    }
    let records = journal.records();
    for (removed, note) in [
        (ItemFiles::beside(&records).remove(), "item_files_left"),
        (
            WordPictureFiles::beside(&records).remove(),
            "word_pictures_left",
        ),
    ] {
        if let Err(error) = removed {
            tracing::debug!(%error, "copies made for a run's agents could not be removed");
            journal.note(note);
        }
    }
}
