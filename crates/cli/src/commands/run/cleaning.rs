//! The project's own commands that clean up after a tree of a run, before the tree goes.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use yw_run::RunKey;
use yw_run_local::{
    Agents, Checker, Environment, NotCleaned, Owner, Place, RunSettings, Saved, StageRecords,
    Trees, WhyNotCleaned, cleaning_records,
};

use super::super::agents::run_variable;
use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::lease::UNHEARD_LIMIT;
use super::stop::stop_on_signals;
use crate::context::{Connection, Context};
use crate::failure::sentence;

/// How long the commands may take, all of them together.
pub(in crate::commands::run) const CLEAN_UP_TIME: Duration = Duration::from_secs(5 * 60);

/// Cleans up after `tree`, which the run is about to let go of, and takes it back to its commit. A
/// command that fails is told of and keeps no tree. Nothing runs in a tree with work that no commit
/// holds, since taking it back would erase that.
pub(super) async fn clean_up_after(
    tree: &Path,
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &Record,
    ctx: &Context,
) {
    let Some(settings) = cleans_up(record) else {
        return;
    };
    if !may_change(connection, record, ctx).await {
        journal.note("nothing cleaned up: the run may not hold its worktree of the pool any more");
        return;
    }
    let Some(saved) = saved_in(tree, trees, journal) else {
        return;
    };
    let key = record.progress.run.key();
    say_it_cleans_up(key, ctx);
    // The signal that ended the run may not end these, and the next one does.
    let (stop, _heard) = stop_on_signals(journal);
    // Nobody else may get the worktree while they run.
    let watch = record.lease.as_ref().map(|lease| {
        let stop = Arc::clone(&stop);
        let has_work = record.progress.run.pipeline().has_work();
        lease.watch(connection, ctx, stop, journal, has_work, UNHEARD_LIMIT)
    });
    let watch = match watch.transpose() {
        Ok(watch) => watch,
        Err(failure) => {
            tracing::debug!(code = failure.code, "the hold on the slot is not kept up");
            journal.note("nothing cleaned up: the hold on the worktree could not be kept up");
            return;
        }
    };
    let records = cleaning_records(&journal.records(), &record.progress.run);
    for uncleaned in run_commands_after(key, tree, settings, records, stop, ctx) {
        journal.note(&uncleaned.to_string());
        ctx.printer.warn(&format!(
            "{} yw run log {key} lists what it printed.",
            sentence(&uncleaned.to_string())
        ));
    }
    drop(watch);
    if may_change(connection, record, ctx).await {
        take_back(tree, trees, &saved, journal);
    } else {
        journal.note(
            "the tree stays as it is: the run may not hold its worktree of the pool any more",
        );
    }
}

/// The same for a tree that the run has for itself alone and nobody else can get. Which commands did not
/// clean up.
pub(super) fn clean_up_alone(
    tree: &Path,
    trees: &Trees,
    journal: &Journal,
    record: &Record,
    ctx: &Context,
) -> Vec<NotCleaned> {
    let Some(settings) = cleans_up(record) else {
        return Vec::new();
    };
    let Some(saved) = saved_in(tree, trees, journal) else {
        return Vec::new();
    };
    let key = record.progress.run.key();
    say_it_cleans_up(key, ctx);
    let (stop, _heard) = stop_on_signals(journal);
    let records = cleaning_records(&journal.records(), &record.progress.run);
    let uncleaned = run_commands_after(key, tree, settings, records, stop, ctx);
    for uncleaned in &uncleaned {
        journal.note(&uncleaned.to_string());
    }
    take_back(tree, trees, &saved, journal);
    uncleaned
}

/// The settings the run began by, when commands of theirs clean up after a tree.
fn cleans_up(record: &Record) -> Option<&RunSettings> {
    let settings = record.policy.as_ref().map(|policy| &policy.settings);
    settings.filter(|settings| !settings.clean_up.is_empty())
}

fn say_it_cleans_up(key: &RunKey, ctx: &Context) {
    ctx.printer.note(&format!(
        "run {key} cleans up after its tree. Ctrl-C ends that, and the tree goes all the same."
    ));
}

/// Where `tree` stands, when commands may run in it: all its work is in a commit.
fn saved_in(tree: &Path, trees: &Trees, journal: &Journal) -> Option<Saved> {
    match trees.saved_at(tree) {
        Ok(Some(saved)) => Some(saved),
        Ok(None) => {
            journal.note("nothing cleaned up: the tree holds changes that no commit has");
            None
        }
        Err(error) => {
            tracing::debug!(%error, "whether the tree can be cleaned up after is not known");
            journal.note("nothing cleaned up: git could not tell what the tree holds");
            None
        }
    }
}

fn take_back(tree: &Path, trees: &Trees, saved: &Saved, journal: &Journal) {
    if let Err(error) = trees.take_back(tree, saved) {
        tracing::debug!(%error, "the tree is not back at its commit");
        journal.note("what the clean-up commands left in the tree could not be removed");
    }
}

/// Whether the tree of the run is still its own to change: one of the pool is while the run holds it.
async fn may_change(connection: &Connection, record: &Record, ctx: &Context) -> bool {
    match &record.lease {
        Some(lease) => lease
            .confirm_if_present(connection, ctx)
            .await
            .unwrap_or_else(|failure| {
                tracing::debug!(code = failure.code, "the hold on the slot is not confirmed");
                false
            }),
        None => true,
    }
}

/// Runs what cleans up after `tree` by `settings`, in the environment of the commands that prepare
/// one, until `stop` is raised. What they print goes to `records`. Answers which did not clean up.
pub(super) fn run_commands_after(
    run: &RunKey,
    tree: &Path,
    settings: &RunSettings,
    records: io::Result<StageRecords>,
    stop: Arc<AtomicBool>,
    ctx: &Context,
) -> Vec<NotCleaned> {
    let records = match records {
        Ok(records) => records,
        Err(error) => {
            let why = format!("no place could be made for what it prints: {error}");
            let not_run = settings.clean_up.iter().map(|command| NotCleaned {
                command: command.name.clone(),
                why: WhyNotCleaned::NotRun(why.clone()),
            });
            return not_run.collect();
        }
    };
    let locations = ctx.locations().ok();
    let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
    let environment = Environment::new(&own, &settings.variables);
    let place = Place {
        owner: Owner::run(run),
        tree,
        records: &records,
    };
    Checker::new(environment, Agents::GRACE, stop).clean_up(
        &settings.clean_up,
        place,
        CLEAN_UP_TIME,
    )
}
