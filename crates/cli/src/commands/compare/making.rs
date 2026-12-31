//! Making the attempts of a comparison, one after the other, as far as the money reaches.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use time::OffsetDateTime;

use yw_comparison::{Attempt, Comparison, End, Ended, Fitness, Name, Next, Price};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_run::{ItemBrief, RunKey};
use yw_run_local::{
    Agents, Beginning, Checker, Environment, Judge, Owner, RepositoryError, Room, ToJudge,
    write_patch,
};

use super::ends::{Known, known_of, price_of};
use super::inputs::Inputs;
use super::journal::Journal;
use super::reading::{Prepared, Task, Way, no_repository};
use super::record::{LookedAt, Made, VERSION};
use super::surroundings::{PROJECT, surroundings};
use super::wording::ended_in_short;
use crate::commands::kept::{clear, private_dir};
use crate::commands::run::attempt::{self, Attempted, NotMade, clean_up_left, variable_of};
use crate::commands::stop_signals::{signals, stopped};
use crate::commands::trees_root::runs_root;
use crate::context::Context;
use crate::failure::Failure;

/// The folder for the repositories of the work that is under way. None of them outlives the attempt
/// that it is for: the next one could read there how the task was done.
pub(super) struct Rooms(PathBuf);

impl Rooms {
    /// Those for what is known as `name`, beside the trees of the runs of `checkout`.
    pub(super) fn of(checkout: &Path, name: &str) -> Self {
        Self(runs_root(checkout).join(format!("compare-{name}")))
    }

    /// An empty one for the part of the work called `name`.
    fn emptied(&self, name: &str) -> Result<PathBuf, Failure> {
        let room = self.0.join(name);
        let made = clear(&room).and_then(|()| private_dir(&room));
        made.map_err(|error| no_room(&room, &error))?;
        Ok(room)
    }

    /// Deletes all of them, and the folder of the trees when nothing else is in it.
    ///
    /// # Errors
    /// A [`Failure`] when something of them stays.
    pub(super) fn clear(&self) -> Result<(), Failure> {
        clear(&self.0).map_err(|error| no_room(&self.0, &error))?;
        if let Some(trees) = self.0.parent() {
            // The trees of runs lie there too.
            let _ = fs::remove_dir(trees);
        }
        Ok(())
    }
}

fn no_room(room: &Path, error: &std::io::Error) -> Failure {
    let message = format!("{} cannot be emptied: {error}.", room.display());
    Failure::config("comparison_impossible", message)
}

/// Why no more attempts are made now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Halt {
    /// Every attempt that was asked for has ended.
    Done,
    /// No attempt was asked for: every task is left out.
    NoTasks,
    /// The money does not reach for the next one.
    NoMoney,
    /// As many as there are configurations ended one after the other without a verdict.
    NoVerdicts,
}

/// Whoever makes the attempts of a comparison.
pub(super) struct Maker<'a> {
    pub(super) prepared: &'a Prepared,
    pub(super) rooms: Rooms,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) ctx: &'a Context,
}

/// What came of an attempt.
struct Outcome {
    ended: Ended,
    attempted: Attempted,
    put_back: Vec<String>,
}

impl Maker<'_> {
    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Looks whether the tasks can be compared, and whether every configuration can begin with one
    /// of them. What the checks print goes into `folder`, and the work is known by `key` to them.
    ///
    /// # Errors
    /// A [`Failure`] when a configuration cannot begin, or a person stopped it.
    pub(super) fn look(
        &self,
        key: &RunKey,
        folder: &Path,
    ) -> Result<BTreeMap<Name, Fitness>, Failure> {
        let surrounded = surroundings(self.ctx, &self.prepared.checkout, folder)?;
        let mut fitness = BTreeMap::new();
        for (place, task) in (1..).zip(&self.prepared.tasks) {
            let name = &task.known.name;
            self.ctx.printer.note(&format!("looks at the task {name}"));
            let trees = self.rooms.emptied("look")?;
            let records = folder.join("outputs").join(format!("{place}"));
            let room = Room {
                trees: &trees,
                records: &records,
            };
            let looked =
                self.with_judge(key, &surrounded, |judge| judge.look_at(&task.known, room));
            for left in &looked.left {
                self.ctx.printer.warn(&format!("The task {name}: {left}."));
            }
            let found = looked.fitness.ok_or_else(stopped)?;
            fitness.insert(name.clone(), found);
        }
        let is_fit = |task: &&Task| {
            let found = fitness.get(&task.known.name);
            !matches!(found, Some(Fitness::Unfit { .. }) | None)
        };
        if let Some(task) = self.prepared.tasks.iter().find(is_fit) {
            for way in &self.prepared.ways {
                let room = self.rooms.emptied("look")?;
                self.begin(way, task, &room.join("begun"))
                    .map_err(|error| self.cannot_begin(way, &error))?;
            }
        }
        self.rooms.clear()?;
        Ok(fitness)
    }

    /// Makes the attempts that `comparison` still asks for, and writes each down in `journal`
    /// before it spends anything and once it has ended. Nothing it is made from may have become
    /// unlike `inputs`.
    ///
    /// # Errors
    /// A [`Failure`] when a person stopped it, when something it is made from has changed, or when
    /// an attempt cannot be made or written down.
    pub(super) fn go_on(
        &self,
        comparison: &mut Comparison,
        inputs: &Inputs,
        journal: &Journal,
    ) -> Result<Halt, Failure> {
        let is_unfit = |fitness: &Fitness| matches!(fitness, Fitness::Unfit { .. });
        if comparison.fitness().values().all(is_unfit) {
            return Ok(Halt::NoTasks);
        }
        let configurations = comparison.plan().configurations().len();
        let mut without_verdict = 0;
        loop {
            if self.is_stopped() {
                return Err(stopped());
            }
            match comparison.next() {
                Next::Nothing => return Ok(Halt::Done),
                Next::NoMoney(_) => return Ok(Halt::NoMoney),
                Next::Make(_) if without_verdict == configurations => return Ok(Halt::NoVerdicts),
                Next::Make(_) => {}
            }
            unchanged(inputs, &self.prepared.inputs()?)?;
            let Some(attempt) = comparison.begin().cloned() else {
                return Ok(Halt::NoMoney);
            };
            let ended = self.make(&attempt, journal)?;
            let is_stopped = ended.end == End::Stopped;
            match ended.end {
                End::Accepted | End::NotAccepted { .. } => without_verdict = 0,
                End::Environment { .. } | End::Undetermined { .. } => without_verdict += 1,
                End::Stopped => {}
            }
            let written = comparison.end(attempt.number, ended);
            written
                .map_err(|error| Failure::config("comparison_impossible", format!("{error}.")))?;
            if is_stopped {
                return Err(stopped());
            }
        }
    }

    /// Makes one attempt and writes it down.
    fn make(&self, attempt: &Attempt, journal: &Journal) -> Result<Ended, Failure> {
        let slot = &attempt.slot;
        let way = self.prepared.way(&slot.configuration);
        let task = self.prepared.task(&slot.task);
        let (way, (place, task)) = way.zip(task).ok_or_else(|| {
            let message = format!(
                "The comparison has no {} by {}.",
                slot.task, slot.configuration
            );
            Failure::config("comparison_impossible", message)
        })?;
        let mut made = Made {
            version: VERSION,
            attempt: attempt.clone(),
            began_at: OffsetDateTime::now_utc(),
            before: None,
            done: None,
            last: None,
            put_back: Vec::new(),
            left: Vec::new(),
        };
        journal.write_made(&made)?;
        let what = format!(
            "attempt {}: {} by {}, turn {}",
            attempt.number, slot.task, slot.configuration, slot.turn
        );
        self.ctx.printer.note(&what);
        let result = self.work_and_judge(way, (ItemId(place), task), &mut made, journal);
        let cleared = self.rooms.clear();
        let outcome = match result {
            Ok(outcome) => outcome,
            // Nothing of it was spent, so it is as if a person had stopped it: it comes again.
            Err(NotMade::NotBegun(failure)) => {
                made.attempt.ended = Some(Ended {
                    end: End::Stopped,
                    took: Duration::ZERO,
                    price: Price::Known(yw_comparison::Money::default()),
                });
                journal.write_made(&made)?;
                return Err(if self.is_stopped() {
                    stopped()
                } else {
                    failure
                });
            }
            // What it spent is not known, and it counts by its limit as long as it has no end.
            Err(NotMade::BrokenOff(failure)) => return Err(failure),
        };
        made.done = outcome.attempted.done;
        made.last = outcome.attempted.stages.last().map(|stage| stage.stage);
        made.put_back = outcome.put_back;
        made.left.extend(outcome.attempted.left);
        made.left
            .extend(cleared.as_ref().err().map(|left| left.message.clone()));
        made.attempt.ended = Some(outcome.ended.clone());
        journal.write_made(&made)?;
        for left in &made.left {
            self.ctx
                .printer
                .warn(&format!("Attempt {}: {left}", attempt.number));
        }
        self.ctx.printer.note(&format!(
            "attempt {} {}",
            attempt.number,
            ended_in_short(&outcome.ended)
        ));
        // The next attempt could read there what this one did.
        cleared.map(|()| outcome.ended)
    }

    /// Has the work done in a repository of its own, and has it judged in another one.
    fn work_and_judge(
        &self,
        way: &Way,
        (item, task): (ItemId, &Task),
        made: &mut Made,
        journal: &Journal,
    ) -> Result<Outcome, NotMade> {
        let number = made.attempt.number;
        let folder = journal.of_attempt(number);
        let key = journal.key().of_part(&number.to_string());
        let key = key.map_err(NotMade::NotBegun)?;
        let room = self.rooms.emptied(&number.to_string());
        let room = room.map_err(NotMade::NotBegun)?;
        let repository = self.repository(&room);
        let before = self
            .begin(way, task, &repository)
            .map_err(|error| NotMade::NotBegun(self.cannot_begin(way, &error)))?;
        made.before = Some(before.clone());
        let surrounded = surroundings(self.ctx, &repository, &folder);
        let surrounded = surrounded.map_err(NotMade::NotBegun)?;
        let attempted = attempt::Attempt {
            key: key.clone(),
            task: ItemBrief {
                id: item,
                title: task.known.title.as_str(),
                text: &task.text,
                files: None,
            },
            file: &way.configured.run,
            settings: &way.settings,
            pipeline: &way.pipeline,
        };
        let mut attempted = attempted.make(&self.stop, &surrounded)?;
        let last = attempted.stages.last().map(|stage| stage.stage);
        let mut put_back = Vec::new();
        let end = match known_of(&attempted.run, last) {
            Known::Ended(end) => end,
            Known::Work => match &attempted.done {
                Some(done) => {
                    let work = ToJudge {
                        repository: &repository,
                        before: &before,
                        done,
                    };
                    let judged = self
                        .judged(&key, &work, task, &room, &folder.join("judge"))
                        .map_err(NotMade::BrokenOff)?;
                    put_back = judged.put_back;
                    attempted.left.extend(judged.left);
                    judged.end
                }
                None => End::Environment {
                    why: attempted.left.join("; "),
                },
            },
        };
        if let Some(done) = attempted.done.as_ref().filter(|done| **done != before)
            && let Err(error) = write_patch(&repository, &before, done, &journal.patch(number))
        {
            let left = format!("its work was not written down as a patch: {error}");
            attempted.left.push(left);
        }
        let spent = attempted.run.spent();
        Ok(Outcome {
            ended: Ended {
                end,
                took: spent.worked().try_into().unwrap_or_default(),
                price: price_of(spent),
            },
            attempted,
            put_back,
        })
    }

    fn judged(
        &self,
        key: &RunKey,
        work: &ToJudge<'_>,
        task: &Task,
        room: &Path,
        folder: &Path,
    ) -> Result<yw_run_local::Judged, Failure> {
        // The agents could write into their own.
        let surrounded = surroundings(self.ctx, work.repository, folder)?;
        let records = folder.join("outputs");
        let room = Room {
            trees: room,
            records: &records,
        };
        Ok(self.with_judge(key, &surrounded, |judge| {
            judge.judge(work, &task.known.accept, room)
        }))
    }

    /// Lets `ask` ask a judge whose commands have the environment of `surrounded`.
    fn with_judge<T>(
        &self,
        key: &RunKey,
        surrounded: &Context,
        ask: impl FnOnce(&Judge<'_>) -> T,
    ) -> T {
        let settings = &self.prepared.shared;
        let own = variable_of(surrounded);
        let checker = |stop| {
            let environment = Environment::new(&own, &settings.variables);
            Checker::new(environment, Agents::GRACE, stop)
        };
        ask(&Judge {
            source: &self.prepared.source,
            settings,
            project: PROJECT,
            checker: &checker(Arc::clone(&self.stop)),
            clean_up: &|commands, place, time| {
                // The signal that ended the checks may not end these, and the next one does.
                let (stop, _heard) = signals();
                checker(stop).clean_up(commands, place, time)
            },
            owner: Owner::run(key),
        })
    }

    /// The repository for an attempt in `room`. It is called what the checkout is.
    fn repository(&self, room: &Path) -> PathBuf {
        let name = self.prepared.checkout.file_name();
        room.join(name.unwrap_or("work".as_ref()))
    }

    /// Makes the repository at `place` that an attempt at `task` by `way` begins in.
    fn begin(&self, way: &Way, task: &Task, place: &Path) -> Result<CommitSha, RepositoryError> {
        let folders = task.known.known.iter().chain(&way.configured.files);
        let folders: Vec<&Path> = folders.map(PathBuf::as_path).collect();
        let beginning = Beginning {
            at: &task.known.at,
            folders: &folders,
            project: PROJECT,
        };
        let source = &self.prepared.source;
        let before = source.begin(place, &beginning)?;
        let time = way.settings.limits.time().unsigned_abs();
        source.bring_copied(place, &way.settings.copy, time, &self.stop)?;
        Ok(before)
    }

    fn cannot_begin(&self, way: &Way, error: &RepositoryError) -> Failure {
        if self.is_stopped() {
            return stopped();
        }
        let mut failure = no_repository(error);
        let name = way.name();
        failure.message = format!("The configuration {name} cannot begin: {}", failure.message);
        failure
    }

    /// Clears away what the process left that made the last attempt of `made` and was cut off.
    ///
    /// # Errors
    /// A [`Failure`] when something of it stays.
    pub(super) fn clear_away(&self, made: &[Made], journal: &Journal) -> Result<(), Failure> {
        let cut_off = made.last().filter(|made| made.attempt.ended.is_none());
        if let Some(cut_off) = cut_off
            && let Some(way) = self.prepared.way(&cut_off.attempt.slot.configuration)
        {
            let number = cut_off.attempt.number;
            let room = self.rooms.0.join(number.to_string());
            let key = journal.key().of_part(&number.to_string())?;
            let repository = self.repository(&room);
            let folder = journal.of_attempt(number).join("cut-off");
            let surrounded = surroundings(self.ctx, &repository, &folder)?;
            let trees = [
                (runs_root(&repository).join(key.as_str()), &way.settings),
                (room.join("judged"), &self.prepared.shared),
            ];
            for (tree, settings) in trees {
                for left in clean_up_left(&key, &tree, settings, &folder, &surrounded) {
                    self.ctx.printer.warn(&format!("Attempt {number}: {left}."));
                }
            }
        }
        self.rooms.clear()
    }
}

/// That nothing a comparison is made from is unlike what it `began` with.
///
/// # Errors
/// A [`Failure`] naming what is.
pub(super) fn unchanged(began: &Inputs, now: &Inputs) -> Result<(), Failure> {
    let unlike = now.unlike(began);
    if unlike.is_empty() {
        return Ok(());
    }
    let message = format!(
        "Something that the comparison is made from has changed since it began: {}. Put that back to go on \
         with it, or compare what there is now by yw compare run.",
        unlike.join(", ")
    );
    Err(Failure::refused("comparison_inputs_changed", message))
}

/// Writes down what the look at the tasks found.
///
/// # Errors
/// A [`Failure`] when it cannot be written.
pub(super) fn write_looked_at(
    journal: &Journal,
    tasks: BTreeMap<Name, Fitness>,
) -> Result<LookedAt, Failure> {
    let looked_at = LookedAt {
        version: VERSION,
        tasks,
    };
    journal.write_looked_at(&looked_at)?;
    Ok(looked_at)
}
