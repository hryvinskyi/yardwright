//! Asking the program that the run settings name for evidence of what became of an issue.

use yw_domain::tracker::LabelEventRef;
use yw_run_local::{LabelFacts, LabelVerifier, run_label_verifier, trusted_verifier};

use super::Record;

pub(super) fn proof(
    record: &Record,
    verifier: &LabelVerifier,
    facts: &LabelFacts,
) -> Result<LabelEventRef, String> {
    let deadline = verifier.deadline().map_err(|error| error.to_string())?;
    let place = record.progress.run.workplace();
    let folders = std::iter::once(&record.checkout).chain(place.map(|place| &place.tree));
    let program = trusted_verifier(verifier, folders).map_err(|error| error.to_string())?;
    run_label_verifier(&program, facts, deadline).map_err(|error| error.to_string())
}
