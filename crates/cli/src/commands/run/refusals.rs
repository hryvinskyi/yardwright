//! What a person is told when a run cannot be worked on, whatever was asked of it.

use yw_run::RunKey;

use crate::failure::{Failure, sentence};

pub(super) fn driven(key: &RunKey, process: Option<u32>) -> Failure {
    let by = process.map_or_else(
        || "another process".to_owned(),
        |id| format!("process {id}"),
    );
    Failure::refused(
        "run_at_work",
        format!("Run {key} is at work in {by}; yw run stop {key} stops it."),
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
