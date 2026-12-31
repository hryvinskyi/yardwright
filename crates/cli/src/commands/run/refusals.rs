//! What a person is told when a run cannot be worked on, whatever was asked of it.

use yw_run::RunKey;

use super::super::journal::Journal;
use super::super::report::is_cleaning_up;
use crate::failure::{Failure, sentence};

const AT_WORK: &str = "run_at_work";

/// Another process holds the run in `journal`.
pub(super) fn held(journal: &Journal) -> Failure {
    if journal.is_being_deleted() {
        return being_deleted(journal.key());
    }
    worked_on(journal)
}

/// The same for the process that may delete the run's work, when that waits for another one.
pub(super) fn worked_on(journal: &Journal) -> Failure {
    let (key, process) = (journal.key(), journal.driver());
    // Its work is done then, and to stop it would only cut the clean-up short.
    if is_cleaning_up(journal) {
        let by = named(process);
        return Failure::refused(
            AT_WORK,
            format!("Run {key} cleans up after its tree in {by}; ask again when that is done."),
        );
    }
    driven(key, process)
}

/// Another process deletes the work of the run.
pub(super) fn being_deleted(key: &RunKey) -> Failure {
    Failure::refused(
        "run_being_deleted",
        format!("Another process deletes the work of run {key}; ask again when that is done."),
    )
}

pub(super) fn driven(key: &RunKey, process: Option<u32>) -> Failure {
    let by = named(process);
    Failure::refused(
        AT_WORK,
        format!("Run {key} is at work in {by}; yw run stop {key} stops it."),
    )
}

fn named(process: Option<u32>) -> String {
    process.map_or_else(
        || "another process".to_owned(),
        |id| format!("process {id}"),
    )
}

pub(super) fn no_run(key: &RunKey) -> Failure {
    Failure::config(
        "no_such_run",
        format!(
            "There is no run {} on this machine; yw run status lists them.",
            key.as_str()
        ),
    )
}

pub(super) fn unwritable(key: &RunKey, error: &std::io::Error) -> Failure {
    Failure::config(
        "unwritable_run",
        sentence(&format!(
            "run {} cannot be written down: {error}",
            key.as_str()
        )),
    )
}

#[cfg(test)]
mod tests {
    use yw_run_local::StageResult;

    use super::*;
    use crate::commands::run::report::tests::at_its_clean_up;

    #[test]
    fn a_run_that_cleans_up_is_not_told_as_at_work_nor_to_be_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let rows = "[[run.clean_up]]\nname = 'stack'\ncommand = 'true'";
        let journal = at_its_clean_up(dir.path(), rows, StageResult::Running);
        let _driving = journal.drive().unwrap().unwrap();
        let process = std::process::id();
        assert_eq!(
            held(&journal).message,
            format!(
                "Run r-0123456789ab cleans up after its tree in process {process}; ask again when that is done."
            )
        );
    }
}
