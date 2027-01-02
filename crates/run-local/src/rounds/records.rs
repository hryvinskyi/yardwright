//! Where a run keeps what its programs read and print, a directory for each piece of its work.

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use yw_domain::run::pipeline::PipelineName;
use yw_run::output::OutputStage;
use yw_run::{Run, Workplace};

use crate::environment::Owner;
use crate::launch::Place;
use crate::outputs::StageRecords;

/// Each state and round keeps its records in its own directory.
pub(super) fn records_of(root: &Path, run: &Run) -> Result<StageRecords, String> {
    records_at(
        root,
        name_of(run),
        OutputStage::of(run.state().plain()),
        run,
    )
}

/// The same for the commands of `step`, which judge the work beside the step that the run stands on.
pub(super) fn records_beside(
    root: &Path,
    run: &Run,
    step: &PipelineName,
) -> Result<StageRecords, String> {
    let name = format!("{}-beside-{step}", name_of(run));
    records_at(root, name, OutputStage::Checking, run)
}

fn records_at(
    root: &Path,
    name: String,
    stage: OutputStage,
    run: &Run,
) -> Result<StageRecords, String> {
    let round = run.fixes().saturating_add(1);
    let dir = root.join(&name);
    StageRecords::make(root, name, stage, round)
        .map_err(|error| format!("{} could not be made: {error}", dir.display()))
}

/// What the directory is called of the work that `run` does now.
fn name_of(run: &Run) -> String {
    let mut name = format!("{}-{}", run.fixes(), run.state().name());
    if run.asked() > 0 {
        let _ = write!(name, "-after-{}-answers", run.asked());
    }
    let words = run.told().len() + run.heard().len();
    if words > 0 {
        let _ = write!(name, "-after-{words}-words");
    }
    // A run that went back knows fewer words again, and has other work for its agents.
    if let Some(last) = run.turns().returns().last() {
        let _ = write!(name, "-after-return-{}", last.number.get());
    }
    let reviews = run.reviews_requested();
    if reviews > 0 {
        let _ = write!(name, "-after-{reviews}-requests");
    }
    name
}

/// Where the commands print to that prepare the tree opened for the member of `run`.
///
/// # Errors
/// The directory cannot be made.
pub fn opening_records(records: &Path, run: &Run) -> io::Result<StageRecords> {
    let round = run.fixes().saturating_add(1);
    StageRecords::make(records, "opened".to_owned(), OutputStage::Opening, round)
}

/// Where the commands print to that clean up after the tree of `run`.
///
/// # Errors
/// The directory cannot be made.
pub fn cleaning_records(records: &Path, run: &Run) -> io::Result<StageRecords> {
    let round = run.fixes().saturating_add(1);
    StageRecords::make(
        records,
        "cleaning".to_owned(),
        OutputStage::Preparing,
        round,
    )
}

pub(super) fn step_place<'p>(
    run: &'p Run,
    place: &'p Workplace,
    records: &'p StageRecords,
) -> Place<'p> {
    Place {
        owner: Owner::run(run.key()),
        tree: &place.tree,
        records,
    }
}
