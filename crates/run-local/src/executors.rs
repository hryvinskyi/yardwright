//! Running commands of a run in another place than this machine: a program that is plugged in lends the
//! place, and what a command comes to there is taken as what it comes to here.
//!
//! A command that is to run there never runs on this machine instead. Where there is no such place, the
//! command says nothing of the work.

mod lent;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::ExitStatus;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use thiserror::Error;
use time::OffsetDateTime;
use yw_domain::commit::CommitSha;
use yw_domain::run::story::{cut_at_word, plain_line};
use yw_extension::{
    Asking, ExecuteAnswer, ExecuteRequest, ProvideAnswer, ProvideRequest, ReleaseAnswer,
    ReleaseRequest,
};
use yw_extension_host::Called;
use yw_run::output::OutputEnd;
use yw_run::{ExecutorName, Pipeline};

pub use self::lent::{LentPlace, LentPlaces};
use crate::commands::{Commands, On, Ran, ShellCommand, Unfinished};
use crate::extensions::recorded::{Means, Recorded, ask_recorded};
use crate::extensions::{Extensions, Ready, Use};
use crate::launch::Place;
use crate::settings::{CheckCommand, ExecutorSettings, RunSettings};
use crate::trees::{Trees, commit_at, overlooked_in};

/// What the names of the files begin with that hold what a program said of a place, and what else it
/// printed.
const PLACE: [&str; 2] = ["place", "place-errors"];

/// The same of a command that ran there. What it printed is in the second.
const COMMAND: [&str; 2] = ["placed", "placed-output"];

/// How many characters of a text of a program are told.
const LONGEST: usize = 500;

/// Why a place is not given up when nothing is asked in time.
const NO_TIME: &str = "the time for it was over";

/// The places that commands of one run can run in.
pub struct Executors<'a> {
    settings: &'a RunSettings,
    extensions: &'a Extensions,
    trees: &'a Trees,
    lent: LentPlaces,
    /// The places that were asked for since this began.
    standing: Mutex<Vec<Standing>>,
    /// Held while a place is made ready, so that commands that run at the same time share one.
    turn: Mutex<()>,
}

/// A command of a pipeline is to run where the settings know no place.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("its command '{command}' runs on '{executor}', and run.executors has none of that name")]
pub struct UnknownExecutor {
    command: String,
    executor: ExecutorName,
}

/// Whether the `settings` have every executor that the commands of the `pipeline` run on.
///
/// # Errors
/// The first command whose executor they have not.
pub fn knows_executors_of(
    settings: &RunSettings,
    pipeline: &Pipeline,
) -> Result<(), UnknownExecutor> {
    for command in pipeline.commands() {
        if let Some(executor) = &command.on
            && !settings.executors.iter().any(|one| one.name == *executor)
        {
            return Err(UnknownExecutor {
                command: command.name.clone(),
                executor: executor.clone(),
            });
        }
    }
    Ok(())
}

/// What is not given up, or may not be.
#[derive(Debug, Error)]
#[error("the place {} of the executor '{}' is not given up: {why}", place.name, place.executor)]
pub struct StillLent {
    /// The place.
    pub place: LentPlace,
    /// Why.
    pub why: String,
}

/// A place that stands.
struct Standing {
    lent: LentPlace,
    /// The commit whose work it has.
    has: CommitSha,
    /// The commands that prepare it and failed there.
    failed: Vec<CheckCommand>,
}

/// Who has something done in a place, where the work lies, and until when.
struct Caller<'c> {
    commands: &'c Commands<'c>,
    place: Place<'c>,
    until: Instant,
}

impl<'a> Executors<'a> {
    /// The places of these `settings`, which the `extensions` lend, for work in `trees`. What is lent is
    /// noted beside `records`, the folder of the run's records.
    pub fn new(
        settings: &'a RunSettings,
        extensions: &'a Extensions,
        trees: &'a Trees,
        records: &Path,
    ) -> Self {
        Self {
            settings,
            extensions,
            trees,
            lent: LentPlaces::beside(records),
            standing: Mutex::default(),
            turn: Mutex::default(),
        }
    }

    /// Runs the `command` in the place that it names, for the work at `place` and for as long as is `left`.
    /// `end` says for the list of the outputs what the way it ended means.
    pub(crate) fn run(
        &self,
        commands: &Commands<'_>,
        on: On<'_>,
        command: &ShellCommand<'_>,
        place: Place<'_>,
        left: Duration,
        end: impl Fn(ExitStatus) -> OutputEnd,
    ) -> Result<Ran, Unfinished> {
        let caller = Caller {
            commands,
            place,
            until: Instant::now() + left,
        };
        if command.evidence_head.is_some() {
            return Err(unfit(
                on.executor,
                "it looks for evidence in the records of the run, which are on this machine alone",
            ));
        }
        let lent = if on.may_be_made {
            self.ready(&caller, self.executor(on.executor)?, command)?
        } else {
            let lent = self.fit_for(on.executor, place.tree);
            let lent = lent.map_err(Unfinished::NotRun)?;
            lent.ok_or_else(|| no_place(on.executor, "none is lent to the run"))?
        };
        let ran = self.execute(&caller, &lent, command, end)?;
        if let Some(prepares) = self.that_prepares(on.executor, command) {
            if ran.status.success() {
                self.is_prepared_by(&lent, prepares)
                    .map_err(Unfinished::NotRun)?;
            } else {
                self.has_failed(&lent, prepares);
            }
        }
        Ok(ran)
    }

    fn executor(&self, name: &ExecutorName) -> Result<&'a ExecutorSettings, Unfinished> {
        let mut executors = self.settings.executors.iter();
        let executor = executors.find(|executor| executor.name == *name);
        executor.ok_or_else(|| unfit(name, "the run settings name no such executor"))
    }

    /// The command of the settings that prepares places of the executor `on` and is this `command`.
    fn that_prepares(
        &self,
        on: &ExecutorName,
        command: &ShellCommand<'_>,
    ) -> Option<&'a CheckCommand> {
        let mut prepare = self.settings.prepare.iter();
        prepare.find(|one| one.on.as_ref() == Some(on) && is_same(one, command))
    }

    /// Whether commands may run in a place of the executor `on` that the run was lent for the work in the
    /// `tree`.
    pub(crate) fn has_lent(&self, on: &ExecutorName, tree: &Path) -> io::Result<bool> {
        Ok(self.fit_for(on, tree)?.is_some())
    }

    /// The last place that the executor `on` made ready for the work in the `tree`, with everything that it
    /// needs. It is not given up yet.
    fn fit_for(&self, on: &ExecutorName, tree: &Path) -> io::Result<Option<LentPlace>> {
        let mut executors = self.settings.executors.iter();
        let needs = executors.find(|one| one.name == *on).map(|one| &one.needs);
        let is_fit = |lent: &LentPlace| {
            lent.executor == *on
                && lent.tree == tree
                && lent.handle.is_some()
                && needs.is_none_or(|needs| needs.unmet_by(&lent.offers).is_empty())
        };
        Ok(self.lent.all()?.into_iter().rfind(is_fit))
    }

    /// Gives up every place that the run was lent for the work at `place`, for `time` at most, all of them
    /// together. Only what the run itself asked for is given up. What is left can be given up by asking once
    /// more.
    pub(crate) fn give_up(
        &self,
        commands: &Commands<'_>,
        place: Place<'_>,
        time: Duration,
    ) -> io::Result<Vec<StillLent>> {
        let caller = Caller {
            commands,
            place,
            until: Instant::now() + time,
        };
        let lent = self.lent.all()?.into_iter();
        let here = lent.filter(|lent| lent.tree == place.tree);
        Ok(here
            .filter_map(|lent| {
                let why = self.release(&caller, &lent).err()?;
                Some(StillLent { place: lent, why })
            })
            .collect())
    }

    fn release(&self, caller: &Caller<'_>, lent: &LentPlace) -> Result<(), String> {
        if caller.left().is_zero() {
            return Err(NO_TIME.to_owned());
        }
        let ready = self.found(&lent.into())?;
        let release = ReleaseRequest {
            protocol: ready.installed.protocol(),
            name: Cow::Borrowed(&lent.name),
            handle: lent.handle.as_deref().map(Cow::Borrowed),
            settings: Cow::Borrowed(&lent.settings),
            seconds_left: caller.left().as_secs(),
        };
        let asked = caller.ask(
            &ready,
            &release,
            &format!("give up {}", lent.executor),
            PLACE,
            |said| match said {
                ReleaseAnswer::Released => OutputEnd::Passed,
                ReleaseAnswer::Kept(_) => OutputEnd::Failed,
            },
        );
        let asked = asked.map_err(|error| format!("it could not be asked for: {error}"))?;
        match &asked.called {
            Called::Answered(ReleaseAnswer::Released) => {
                let mut standing = self.standing();
                standing.retain(|one| one.lent.name != lent.name);
                let forgotten = self.lent.forget(lent);
                forgotten.map_err(|error| format!("its note could not be deleted: {error}"))
            }
            Called::Answered(ReleaseAnswer::Kept(why)) => Err(line(why)),
            Called::Failed(fault) => Err(format!("{fault}. {}", printed(&asked))),
            Called::OutOfTime => Err(NO_TIME.to_owned()),
            Called::Stopped => Err("it was stopped".to_owned()),
        }
    }

    /// The program that lends the place, when it is still the one that the run began with.
    fn found(&self, used: &Use<'_>) -> Result<Ready<'_>, String> {
        let ready = self.extensions.ready(used, self.trees);
        ready.map_err(|why| why.diagnostic().into_owned())
    }

    fn standing(&self) -> MutexGuard<'_, Vec<Standing>> {
        self.standing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes down that the place stands with the work of this `commit`.
    fn stands(&self, lent: &LentPlace, commit: &CommitSha) -> io::Result<()> {
        let mut standing = self.standing();
        self.lent.write(lent)?;
        standing.retain(|one| one.lent.name != lent.name);
        standing.push(Standing {
            lent: lent.clone(),
            has: commit.clone(),
            failed: Vec::new(),
        });
        Ok(())
    }

    /// Writes down that the place, as it stands, is prepared by this `command`.
    fn is_prepared_by(&self, lent: &LentPlace, command: &CheckCommand) -> io::Result<()> {
        let mut standing = self.standing();
        let mut there = standing.iter_mut().map(|one| &mut one.lent);
        let Some(one) = there.find(|one| one.name == lent.name && one.handle == lent.handle) else {
            return Ok(());
        };
        if !one.prepared_by.contains(command) {
            one.prepared_by.push(command.clone());
            self.lent.write(one)?;
        }
        Ok(())
    }

    /// Notes that this `command`, which prepares the place, was run there and failed.
    fn has_failed(&self, lent: &LentPlace, command: &CheckCommand) {
        let mut standing = self.standing();
        let mut there = standing.iter_mut();
        if let Some(one) = there.find(|one| one.lent.name == lent.name) {
            one.failed.push(command.clone());
        }
    }

    /// The commands that were run to prepare the place and failed there.
    fn failed_in(&self, lent: &LentPlace) -> Vec<CheckCommand> {
        let standing = self.standing();
        let mut there = standing.iter();
        let one = there.find(|one| one.lent.name == lent.name);
        one.map(|one| one.failed.clone()).unwrap_or_default()
    }

    /// Has the place asked for again before the next command.
    fn may_be_gone(&self, lent: &LentPlace) {
        self.standing().retain(|one| one.lent.name != lent.name);
    }

    /// The place with the work in it, prepared for the `command`.
    fn ready(
        &self,
        caller: &Caller<'_>,
        executor: &ExecutorSettings,
        command: &ShellCommand<'_>,
    ) -> Result<LentPlace, Unfinished> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let (on, tree) = (&executor.name, caller.place.tree);
        let commit = commit_at(tree).map_err(Unfinished::WorkChanged)?;
        let commit = commit.ok_or_else(|| unfit(on, "the work has no commit"))?;
        let now = OffsetDateTime::now_utc();
        let standing = self
            .standing()
            .iter()
            .find_map(|Standing { lent, has, .. }| {
                let stands = lent.executor == *on
                    && lent.tree == tree
                    && *has == commit
                    && lent.until.is_none_or(|until| now < until);
                stands.then(|| lent.clone())
            });
        let lent = match standing {
            Some(lent) => lent,
            None => self.provide(caller, executor, &commit)?,
        };
        // A place that was made anew has nothing of what prepared the earlier one.
        let here = self.settings.prepare.iter();
        let here = here.filter(|one| one.on.as_ref() == Some(on));
        // The failure of one that prepares it is told already, and keeps none of the others from running.
        let failed = match self.that_prepares(on, command) {
            Some(_) => self.failed_in(&lent),
            None => Vec::new(),
        };
        for before in here.take_while(|one| !is_same(one, command)) {
            if !lent.prepared_by.contains(before) && !failed.contains(before) {
                self.prepare_again(caller, &lent, before)?;
            }
        }
        Ok(lent)
    }

    fn prepare_again(
        &self,
        caller: &Caller<'_>,
        lent: &LentPlace,
        command: &CheckCommand,
    ) -> Result<(), Unfinished> {
        let again = ShellCommand {
            program: &command.name,
            kind: COMMAND[1],
            command: &command.command,
            on: None,
            variables: &[],
            evidence_head: None,
            time: None,
        };
        let ran = self.execute(caller, lent, &again, |status| {
            if status.success() {
                OutputEnd::Passed
            } else {
                OutputEnd::Failed
            }
        })?;
        if !ran.status.success() {
            let why = format!(
                "'{}', which prepares it, failed there ({}). What it printed is in {}",
                command.name,
                ran.status,
                ran.printed.display()
            );
            // To ask for the place once more changes nothing of it.
            return Err(unfit(&lent.executor, &why));
        }
        self.is_prepared_by(lent, command)
            .map_err(Unfinished::NotRun)
    }

    /// Has the program make the place ready with the work of this `commit`.
    fn provide(
        &self,
        caller: &Caller<'_>,
        executor: &ExecutorSettings,
        commit: &CommitSha,
    ) -> Result<LentPlace, Unfinished> {
        let (on, tree) = (&executor.name, caller.place.tree);
        // The program takes the files of the tree for those of the commit.
        if let Some(why) = overlooked_in(tree).map_err(Unfinished::WorkChanged)? {
            let why = format!("nothing says that the tree holds what the commit does: {why}");
            return Err(unfit(on, &why));
        }
        let ready = self
            .found(&executor.into())
            .map_err(|why| unfit(on, &why))?;
        let before = self.lent.of(executor, tree).map_err(Unfinished::NotRun)?;
        let (_, owner) = caller.place.owner.variable();
        let mut lent = before.unwrap_or_else(|| LentPlace::new(executor, tree, owner));
        {
            // Noted first: what is made and not noted is never given up.
            let _standing = self.standing();
            self.lent.write(&lent).map_err(Unfinished::NotRun)?;
        }
        let tree = tree.to_str();
        let tree = tree.ok_or_else(|| unfit(on, "the path of the tree is not UTF-8"))?;
        let context = BTreeMap::from([("run".to_owned(), owner.to_owned())]);
        let provide = ProvideRequest {
            protocol: ready.installed.protocol(),
            name: Cow::Borrowed(&lent.name),
            tree: Cow::Borrowed(tree),
            commit: Cow::Borrowed(commit.as_str()),
            needs: Cow::Borrowed(&executor.needs),
            settings: Cow::Borrowed(&executor.settings),
            seconds_left: caller.left().as_secs(),
            context: Cow::Borrowed(&context),
        };
        let asked = caller.ask(
            &ready,
            &provide,
            &format!("make {on} ready"),
            PLACE,
            |said| match said {
                ProvideAnswer::Ready { .. } => OutputEnd::Passed,
                ProvideAnswer::Unfit(_) => OutputEnd::Failed,
                ProvideAnswer::Broken(_) => OutputEnd::Disturbed,
            },
        );
        let asked = asked.map_err(Unfinished::NotRun)?;
        let where_printed = printed(&asked);
        let (handle, offers, stands) = match asked.called {
            Called::Answered(ProvideAnswer::Ready {
                handle,
                offers,
                stands_seconds,
            }) => (handle, offers, stands_seconds),
            Called::Answered(ProvideAnswer::Unfit(why)) => return Err(unfit(on, &line(&why))),
            Called::Answered(ProvideAnswer::Broken(why)) => {
                return Err(no_place(on, &format!("{} {where_printed}", sentence(&why))));
            }
            Called::Failed(fault) => {
                return Err(no_place(on, &format!("{fault}. {where_printed}")));
            }
            Called::OutOfTime => return Err(Unfinished::OutOfTime),
            Called::Stopped => return Err(Unfinished::Stopped),
        };
        if lent.handle.as_ref() != Some(&handle) {
            lent.prepared_by.clear();
        }
        lent.handle = Some(handle);
        lent.offers = offers;
        let until = stands.map(|seconds| {
            let seconds = i64::try_from(seconds).unwrap_or(i64::MAX);
            OffsetDateTime::now_utc().checked_add(time::Duration::seconds(seconds))
        });
        lent.until = until.flatten();
        self.stands(&lent, commit).map_err(Unfinished::NotRun)?;
        let unmet = executor.needs.unmet_by(&lent.offers);
        if !unmet.is_empty() {
            self.may_be_gone(&lent);
            let unmet: Vec<String> = unmet.iter().map(ToString::to_string).collect();
            return Err(unfit(on, &line(&unmet.join("; "))));
        }
        Ok(lent)
    }

    /// Runs the `command` in the place that was `lent`.
    fn execute(
        &self,
        caller: &Caller<'_>,
        lent: &LentPlace,
        command: &ShellCommand<'_>,
        end: impl Fn(ExitStatus) -> OutputEnd,
    ) -> Result<Ran, Unfinished> {
        let on = &lent.executor;
        if caller.left().is_zero() {
            return Err(Unfinished::OutOfTime);
        }
        let ready = self.found(&lent.into()).map_err(|why| unfit(on, &why))?;
        let handle = lent.handle.as_deref();
        let handle = handle.ok_or_else(|| no_place(on, "it was never ready"))?;
        let environment = caller.commands.environment();
        let variables = environment.elsewhere(caller.place.owner, command.variables);
        let variables = variables.map_err(|name| {
            unfit(
                on,
                &format!("the variable {name} holds something that is not UTF-8"),
            )
        })?;
        let execute = ExecuteRequest {
            protocol: ready.installed.protocol(),
            name: Cow::Borrowed(&lent.name),
            handle: Cow::Borrowed(handle),
            command: Cow::Borrowed(command.command),
            variables: Cow::Borrowed(&variables),
            settings: Cow::Borrowed(&lent.settings),
            seconds_left: caller.left().as_secs(),
        };
        let asked = caller.ask(
            &ready,
            &execute,
            command.program,
            [COMMAND[0], command.kind],
            |said| match said {
                ExecuteAnswer::Ended(status) => end(exit_status(*status)),
                ExecuteAnswer::Lost(_) => OutputEnd::Disturbed,
            },
        );
        let asked = asked.map_err(Unfinished::NotRun)?;
        let why = match &asked.called {
            Called::Answered(ExecuteAnswer::Ended(status)) => {
                return Ok(Ran {
                    status: exit_status(*status),
                    number: asked.errors_number,
                    printed: asked.errors,
                });
            }
            Called::Answered(ExecuteAnswer::Lost(why)) => {
                no_place(on, &format!("{} {}", sentence(why), printed(&asked)))
            }
            Called::Failed(fault) => no_place(on, &format!("{fault}. {}", printed(&asked))),
            Called::OutOfTime => Unfinished::OutOfTime,
            Called::Stopped => Unfinished::Stopped,
        };
        // The command may still be at work there, or the place be gone.
        self.may_be_gone(lent);
        Err(why)
    }
}

impl Caller<'_> {
    fn left(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    /// Asks the program something that the list of the outputs calls `name`. `end_of` says there what its
    /// answer means.
    fn ask<R: Asking>(
        &self,
        ready: &Ready<'_>,
        request: &R,
        name: &str,
        files: [&str; 2],
        end_of: impl FnOnce(&R::Answer) -> OutputEnd,
    ) -> io::Result<Recorded<R::Answer>> {
        let environment = self.commands.environment();
        let means = Means {
            records: self.place.records,
            name,
            files,
            environment: &environment.of_extension(self.place.owner, ready.variables),
            barred: &ready.barred,
            passes: true,
            time: self.left(),
            grace: self.commands.grace(),
            stop: self.commands.stop(),
        };
        ask_recorded(&ready.installed, request, &means, |called| match called {
            Called::Answered(said) => end_of(said),
            Called::Failed(_) => OutputEnd::Disturbed,
            Called::OutOfTime => OutputEnd::OutOfTime,
            Called::Stopped => OutputEnd::Stopped,
        })
    }
}

/// Whether the `command` is the one of the settings, by its name and what is run.
fn is_same(one: &CheckCommand, command: &ShellCommand<'_>) -> bool {
    one.name == command.program && one.command == command.command
}

/// The status of a command that ended with this number.
fn exit_status(number: u8) -> ExitStatus {
    ExitStatus::from_raw(i32::from(number) << 8)
}

fn no_place(on: &ExecutorName, why: &str) -> Unfinished {
    Unfinished::NoPlace(format!("the executor '{on}' has no place for it: {why}"))
}

fn unfit(on: &ExecutorName, why: &str) -> Unfinished {
    Unfinished::Unfit(format!("the executor '{on}' cannot run it: {why}"))
}

/// What a program says of a failure, with a full stop where it ends without one.
fn sentence(why: &str) -> String {
    let mut why = line(why);
    if !why.ends_with(['.', '!', '?', '…']) {
        why.push('.');
    }
    why
}

/// Where all that a program printed is.
fn printed<A>(asked: &Recorded<A>) -> String {
    format!(
        "What it printed is in {} and {}",
        asked.answer.display(),
        asked.errors.display()
    )
}

/// A text of a program as others are told it.
fn line(text: &str) -> String {
    cut_at_word(&plain_line(text), LONGEST)
}
