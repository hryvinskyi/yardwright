//! Whether the limits of a run leave room for what is asked of it once its pull request is open.

use super::super::journal::record::Record;
use super::super::wording::{by_hand, spent, without_its_agent};
use super::resume::Aim;
use crate::failure::Failure;

/// Refuses a run that has spent one of its limits and cannot go on for this `aim` any more.
pub(super) fn within_its_limits(record: &Record, aim: &Aim) -> Result<(), Failure> {
    let instead = without_its_agent(record);
    match aim {
        Aim::GoOn => has_limits_left(record, "work on what you said", &instead),
        Aim::BringInBase => has_limits_left(record, "bring its base in", &instead),
        Aim::Publish => {
            let place = record.progress.run.workplace();
            let by_hand = place.map_or(instead, |place| by_hand(&place.branch));
            has_limits_left(record, "publish what it left", &by_hand)
        }
        Aim::Retarget { .. } => {
            has_limits_left(record, "take its pull request to another base", &instead)
        }
        Aim::GoOnFrom { .. } => {
            has_limits_left(record, "go on from the commits of others", &instead)
        }
    }
}

/// Refuses a run that has spent one of its limits, which cannot do `what` any more: its person can do what
/// `instead` says.
pub(super) fn has_limits_left(record: &Record, what: &str, instead: &str) -> Result<(), Failure> {
    let run = &record.progress.run;
    let Some(limit) = run.limit_before_agent() else {
        return Ok(());
    };
    let (key, spent) = (run.key(), spent(limit));
    Err(Failure::refused(
        "run_limit_spent",
        format!("Run {key} cannot {what}: {spent}. {instead}"),
    ))
}
