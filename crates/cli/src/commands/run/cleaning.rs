//! The project's own commands that clean up after a tree of a run, before the tree goes.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use yw_run::RunKey;
use yw_run_local::{
    Agents, CheckCommand, Checker, Environment, Executors, LentPlace, LentPlaces, NotCleaned,
    Owner, Place, RunSettings, Saved, StageRecords, StillLent, Trees, WhyNotCleaned,
    cleaning_records,
};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::lease::UNHEARD_LIMIT;
use super::super::plugged_in::{in_words, that_lent};
use super::attempt::variable_of;
use super::layout::run_trees;
use super::opened::{opened_path, settings_now};
use super::stop::stop_on_signals;
use super::tree::pooled;
use crate::context::{Connection, Context};
use crate::failure::sentence;

/// How long the commands may take, all of them together.
pub(in crate::commands) const CLEAN_UP_TIME: Duration = Duration::from_secs(5 * 60);

/// How long the programs that lent places may take to get them back, all of them together. It is their own:
/// a command that used up all of its time leaves no place standing.
pub(in crate::commands) const GIVE_UP_TIME: Duration = Duration::from_secs(2 * 60);

/// A tree that a run lets go of.
pub(super) struct LetGo<'a> {
    pub(super) run: &'a RunKey,
    pub(super) tree: &'a Path,
    pub(super) trees: &'a Trees,
    /// The settings that its commands ran by.
    pub(super) settings: &'a RunSettings,
    /// The folder of the run's records.
    pub(super) records: &'a Path,
}

/// Cleans up after `tree`, which the run is about to let go of, and takes it back to its commit. A
/// command that fails is told of and keeps no tree. Nothing runs in a tree with work that no commit
/// holds, since taking it back would erase that; the places that the run was lent go all the same.
pub(super) async fn clean_up_after(
    tree: &Path,
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &Record,
    ctx: &Context,
) {
    let Some(settings) = settings_of(record) else {
        return;
    };
    let (key, records) = (record.progress.run.key(), journal.records());
    let goes = LetGo {
        run: key,
        tree,
        trees,
        settings,
        records: &records,
    };
    let mut saved = None;
    if !settings.clean_up.is_empty() {
        if may_change(connection, record, ctx).await {
            saved = saved_in(tree, trees, journal);
        } else {
            journal
                .note("nothing cleaned up: the run may not hold its worktree of the pool any more");
        }
    }
    if saved.is_none() && !goes.may_have_places() {
        return;
    }
    say_it_cleans_up(key, ctx);
    // The signal that ended the run may not end these, and the next one does.
    let (stop, _heard) = stop_on_signals(journal);
    // Nobody else may get the worktree while they run.
    let lease = record.lease.as_ref().filter(|_| saved.is_some());
    let watch = lease.map(|lease| {
        let stop = Arc::clone(&stop);
        let has_work = record.progress.run.may_work();
        lease.watch(connection, ctx, stop, journal, has_work, UNHEARD_LIMIT)
    });
    let watch = watch.transpose().unwrap_or_else(|failure| {
        tracing::debug!(code = failure.code, "the hold on the slot is not kept up");
        journal.note("nothing cleaned up: the hold on the worktree could not be kept up");
        saved = None;
        None
    });
    let commands = saved.as_ref().map_or(&[][..], |_| &settings.clean_up);
    let printed = cleaning_records(&records, &record.progress.run);
    for left in goes.clean_up(commands, printed, stop, ctx) {
        journal.note(&left);
        warn_of(key, &left, ctx);
    }
    drop(watch);
    let Some(saved) = saved else {
        return;
    };
    if may_change(connection, record, ctx).await {
        take_back(tree, trees, &saved, journal);
    } else {
        journal.note(
            "the tree stays as it is: the run may not hold its worktree of the pool any more",
        );
    }
}

/// The same for a tree that the run has for itself alone and nobody else can get. What was not cleaned up.
pub(super) fn clean_up_alone(
    tree: &Path,
    trees: &Trees,
    journal: &Journal,
    record: &Record,
    ctx: &Context,
) -> Vec<String> {
    let Some(settings) = settings_of(record) else {
        return Vec::new();
    };
    let (key, records) = (record.progress.run.key(), journal.records());
    let goes = LetGo {
        run: key,
        tree,
        trees,
        settings,
        records: &records,
    };
    let has_commands = !settings.clean_up.is_empty();
    let saved = has_commands
        .then(|| saved_in(tree, trees, journal))
        .flatten();
    if saved.is_none() && !goes.may_have_places() {
        return Vec::new();
    }
    say_it_cleans_up(key, ctx);
    let (stop, _heard) = stop_on_signals(journal);
    let commands = saved.as_ref().map_or(&[][..], |_| &settings.clean_up);
    let printed = cleaning_records(&records, &record.progress.run);
    let left = goes.clean_up(commands, printed, stop, ctx);
    for left in &left {
        journal.note(left);
    }
    if let Some(saved) = saved {
        take_back(tree, trees, &saved, journal);
    }
    left
}

/// The places that the run was lent and that still stand though it has no tree any more for whose work they
/// were.
pub(super) fn left_standing(journal: &Journal, record: &Record) -> Vec<LentPlace> {
    let lent = LentPlaces::beside(&journal.records()).all();
    let lent = lent.unwrap_or_else(|error| {
        tracing::debug!(%error, "what the run was lent is not known");
        Vec::new()
    });
    let of_pool = record.lease.as_ref().map(|lease| lease.path.as_path());
    let has = |tree: &Path| {
        if pooled(record) && tree != opened_path(record) {
            of_pool == Some(tree)
        } else {
            tree.exists()
        }
    };
    lent.into_iter().filter(|lent| !has(&lent.tree)).collect()
}

/// Gives those places up. What is left all the same.
pub(super) fn give_up_left_standing(
    journal: &Journal,
    record: &Record,
    ctx: &Context,
) -> Vec<String> {
    let Some(began_with) = settings_of(record) else {
        return Vec::new();
    };
    let left = left_standing(journal, record).into_iter();
    let gone: BTreeSet<PathBuf> = left.map(|lent| lent.tree).collect();
    if gone.is_empty() {
        return Vec::new();
    }
    let (key, records) = (record.progress.run.key(), journal.records());
    ctx.printer.note(&format!(
        "run {key} gives up the places that still stand for it. Ctrl-C ends that."
    ));
    let (stop, _heard) = stop_on_signals(journal);
    let trees = run_trees(record);
    // A tree opened for a person is prepared by the settings of its day, which may list other programs.
    let now = settings_now(record).ok();
    let mut still = Vec::new();
    for tree in &gone {
        let of_opened = now.as_ref().filter(|_| *tree == opened_path(record));
        let settings = of_opened.unwrap_or(began_with);
        let goes = LetGo {
            run: key,
            tree,
            trees: &trees,
            settings,
            records: &records,
        };
        let printed = cleaning_records(&records, &record.progress.run);
        still.extend(goes.clean_up(&[], printed, Arc::clone(&stop), ctx));
    }
    for still in &still {
        journal.note(still);
    }
    still
}

/// The same for a run that somebody goes on with or stops, who is told what is left.
pub(super) fn tidy_places(journal: &Journal, record: &Record, ctx: &Context) {
    let key = record.progress.run.key();
    for still in give_up_left_standing(journal, record, ctx) {
        warn_of(key, &still, ctx);
    }
}

fn warn_of(key: &RunKey, left: &str, ctx: &Context) {
    ctx.printer.warn(&format!(
        "{} yw run log {key} lists what it printed.",
        sentence(left)
    ));
}

/// The settings the run began by.
fn settings_of(record: &Record) -> Option<&RunSettings> {
    record.policy.as_ref().map(|policy| &policy.settings)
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

impl LetGo<'_> {
    /// Whether commands clean up after the tree, or a place may be lent for its work.
    pub(super) fn has_something(&self) -> bool {
        !self.settings.clean_up.is_empty() || self.may_have_places()
    }

    /// Whether a place may be lent for its work.
    fn may_have_places(&self) -> bool {
        self.lent().is_none_or(|lent| !lent.is_empty())
    }

    /// The places that are lent for the work in the tree; none when their notes cannot be read.
    fn lent(&self) -> Option<Vec<LentPlace>> {
        let lent = LentPlaces::beside(self.records).all();
        let lent = lent.inspect_err(|error| tracing::debug!(%error, "what was lent is not known"));
        let here = lent.ok()?.into_iter();
        Some(here.filter(|lent| lent.tree == self.tree).collect())
    }

    /// Runs the `commands`, in the environment of those that prepare a tree, and gives up the places that
    /// were lent for its work, until `stop` is raised. What is printed goes to `printed`. Answers what is
    /// not cleaned up.
    pub(super) fn clean_up(
        &self,
        commands: &[CheckCommand],
        printed: io::Result<StageRecords>,
        stop: Arc<AtomicBool>,
        ctx: &Context,
    ) -> Vec<String> {
        let printed = match printed {
            Ok(printed) => printed,
            Err(error) => {
                let why = format!("no place could be made for what it prints: {error}");
                return self.nothing_done(commands, &why);
            }
        };
        let place = Place {
            owner: Owner::run(self.run),
            tree: self.tree,
            records: &printed,
        };
        let own = variable_of(ctx);
        let environment = Environment::new(&own, &self.settings.variables);
        let checker = Checker::new(environment, Agents::GRACE, stop);
        let told = |left: Vec<NotCleaned>| left.iter().map(ToString::to_string).collect();
        // When the notes cannot be read, whoever reads them next says so.
        let lent = self.lent().unwrap_or_default();
        let lenders = that_lent(&lent, self.settings, self.trees, &|name| ctx.var(name));
        let lenders = match lenders {
            Ok(lenders) => lenders,
            Err(refused) => {
                let why = in_words(&refused);
                let there = |command: &CheckCommand| {
                    lent.iter()
                        .any(|lent| command.on.as_ref() == Some(&lent.executor))
                };
                let (elsewhere, others): (Vec<_>, Vec<_>) =
                    commands.iter().cloned().partition(there);
                let here: Vec<_> = others.into_iter().filter(|one| one.on.is_none()).collect();
                let mut left: Vec<String> = told(checker.clean_up(&here, place, CLEAN_UP_TIME));
                left.extend(self.nothing_done(&elsewhere, &why));
                return left;
            }
        };
        let executors = Executors::new(self.settings, &lenders, self.trees, self.records);
        let checker = checker.with_executors(&executors);
        let mut left: Vec<String> = told(checker.clean_up(commands, place, CLEAN_UP_TIME));
        match checker.give_up_places(place, GIVE_UP_TIME) {
            Ok(lent) => left.extend(lent.iter().map(ToString::to_string)),
            Err(error) => left.push(format!(
                "which places the run was lent is not known: {error}"
            )),
        }
        left
    }

    fn nothing_done(&self, commands: &[CheckCommand], why: &str) -> Vec<String> {
        let not_run = commands.iter().map(|command| {
            let command = command.name.clone();
            let why = WhyNotCleaned::NotRun(why.to_owned());
            NotCleaned { command, why }.to_string()
        });
        not_run.chain(self.still_lent(why)).collect()
    }

    fn still_lent(&self, why: &str) -> Vec<String> {
        let lent = self.lent().unwrap_or_default().into_iter();
        let still = lent.map(|place| StillLent {
            place,
            why: why.to_owned(),
        });
        still.map(|still| still.to_string()).collect()
    }
}
