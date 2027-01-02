//! What makes a tree that is opened for a person ready to work in: the files that git does not keep, and
//! the project's own commands that prepare it.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use yw_run_local::{
    Agents, CheckedOutcome, Checker, CopyError, Environment, Executors, Owner, Place, RunSettings,
    Unfit, opening_records,
};

use super::super::super::agents::run_variable;
use super::super::super::plugged_in::{in_words, lenders};
use super::super::found::Found;
use super::{trees, unready};
use crate::commands::stop_signals::signals;
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// Copies the files into `tree` and runs the commands in it, as `settings` name them.
///
/// # Errors
/// Why the tree is not ready.
pub(super) fn prepared(
    found: &Found,
    tree: &Path,
    settings: &RunSettings,
    ctx: &Context,
) -> Result<(), Failure> {
    if settings.copy.is_empty() && settings.prepare.is_empty() {
        return Ok(());
    }
    // The run's own log tells of its work, and this is none of it.
    let (stop, _heard) = signals();
    let copied = copied(found, tree, settings, &stop);
    if let Err(error @ (CopyError::Stopped | CopyError::OutOfTime)) = &copied {
        return Err(unready(sentence(&error.to_string())));
    }
    // A person can do with a tree that lacks a file, and sees what else it lacks.
    let ran = run_commands(found, tree, settings, stop, ctx);
    match (copied, ran) {
        (Ok(()), ran) => ran,
        (Err(error), Ok(())) => Err(unready(sentence(&error.to_string()))),
        (Err(error), Err(failure)) => Err(unready(format!(
            "{} {}",
            sentence(&error.to_string()),
            failure.message
        ))),
    }
}

/// Copies the files that the settings name now into the opened tree: all that can be.
fn copied(
    found: &Found,
    tree: &Path,
    settings: &RunSettings,
    stop: &AtomicBool,
) -> Result<(), CopyError> {
    let trees = trees(&found.record);
    if !settings.copy.is_empty()
        && let Err(error) = trees.clear_unfinished_copy(tree)
    {
        tracing::debug!(%error, "what a cut-off copying left could not be removed");
    }
    let time = time_of(settings);
    trees.copy_into(tree, &settings.copy, Unfit::IsLeftOut, time, stop)
}

/// How long one part of the preparation may take.
fn time_of(settings: &RunSettings) -> Duration {
    Duration::try_from(settings.limits.time()).unwrap_or_default()
}

fn run_commands(
    found: &Found,
    tree: &Path,
    settings: &RunSettings,
    stop: Arc<AtomicBool>,
    ctx: &Context,
) -> Result<(), Failure> {
    if settings.prepare.is_empty() {
        return Ok(());
    }
    let run = &found.record.progress.run;
    let records = opening_records(&found.journal.records(), run).map_err(|error| {
        unready(format!(
            "The records of the run cannot be written: {error}."
        ))
    })?;
    let locations = ctx.locations().ok();
    let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
    let trees = trees(&found.record);
    let lenders = lenders(settings, &trees, &[], &|name| ctx.var(name))
        .map_err(|refused| unready(sentence(&in_words(&refused))))?;
    let kept = found.journal.records();
    let executors = Executors::new(settings, &lenders, &trees, &kept);
    // Somebody waits for the tree, and prepares it again when they like.
    let checker = Checker::new(
        Environment::new(&own, &settings.variables),
        Agents::GRACE,
        stop,
    )
    .with_executors(&executors)
    .trying_again_after(Vec::new());
    let place = Place {
        owner: Owner::run(run.key()),
        tree,
        records: &records,
    };
    match checker
        .run(&settings.prepare, place, time_of(settings))
        .outcome
    {
        CheckedOutcome::Ran(checks) if checks.passed() => Ok(()),
        CheckedOutcome::Ran(checks) => {
            let failed = checks.all().iter().filter(|check| !check.passed);
            let failed: Vec<&str> = failed.map(|check| check.name.as_str()).collect();
            let failed = failed.join(", ");
            Err(unready(format!("What prepares it failed: {failed}.")))
        }
        CheckedOutcome::OutOfTime => {
            Err(unready("What prepares it took longer than a run may take."))
        }
        CheckedOutcome::Stopped => Err(unready("Its preparation was stopped.")),
        CheckedOutcome::NotRun(why)
        | CheckedOutcome::HeldUp(why)
        | CheckedOutcome::WorkChanged(why)
        | CheckedOutcome::NotIgnored(why) => Err(unready(why)),
    }
}
