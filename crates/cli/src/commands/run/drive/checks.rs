//! The wait for what the forge's checks say of a pull request.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use yw_run_local::{CiSettings, GhForge, Trees};

use super::super::super::journal::record::Record;
use super::super::super::words::SaidOnServer;
use super::super::ci;
use super::super::destination::GH;
use super::super::layout::runs_root;
use super::super::tree::{keep_worktree, pooled};
use super::Stretch;
use crate::failure::Failure;

/// Waits for the checks as `waiting` says, in a time of their own. `is_held` says whether a run that
/// works in a tree of the pool still holds it: without its tree a refusal cannot be fixed.
pub(super) async fn wait(
    stretch: &Stretch<'_>,
    record: &mut Record,
    waiting: &CiSettings,
    words: &SaidOnServer,
    is_held: bool,
) -> Result<(), Failure> {
    let Stretch {
        connection,
        journal,
        settings,
        caller,
        ..
    } = *stretch;
    let stop = &caller.stop;
    let whole =
        Duration::try_from(waiting.longest_wait()).unwrap_or_default() + Duration::from_secs(600);
    let until = Instant::now()
        .checked_add(whole)
        .ok_or_else(|| Failure::config("invalid_run_time", "The CI wait is too large."))?;
    let forge = GhForge::new(Path::new(GH), &record.checkout).with_budget(until, Arc::clone(stop));
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout))
        .with_budget(until, Arc::clone(stop));
    let follower = ci::Watch {
        forge: &forge,
        trees: &trees,
        base: &settings.base,
        settings: waiting,
        stop,
        // A tree that is being given up is on the run's branch no more.
        fixable: !keep_worktree(&record.progress.run)
            && !record.cleanup_pending
            && if pooled(record) {
                is_held
            } else {
                let place = record.progress.run.workplace();
                place.is_some_and(|place| place.tree.exists())
            },
        words,
    };
    caller.begun();
    ci::follow(connection, journal, record, &follower).await?;
    Ok(())
}
