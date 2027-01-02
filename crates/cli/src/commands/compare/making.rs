//! Making the attempts of a comparison, one after the other, as far as the money reaches.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use time::OffsetDateTime;

use yw_comparison::{Attempt, Comparison, End, Ended, Fitness, Money, Next, Price};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::run::story::plain_line;
use yw_run::{ItemBrief, RunKey};
use yw_run_local::{
    Agents, Beginning, Checker, Environment, Judge, Judged, Owner, RepositoryError, RunSettings,
    Stage, ToJudge,
};

use super::ends::{Known, known_of, price_of};
use super::inputs::{Inputs, same, unchanged};
use super::journal::Journal;
use super::reading::{Prepared, Task, Way, no_repository};
use super::record::{Made, VERSION};
use super::rooms::{PartRoom, Rooms};
use super::surroundings::{PROJECT, surroundings};
use super::wording::ended_in_short;
use crate::commands::run::attempt::{
    self, CLEAN_UP_TIME, NotMade, clean_up_left, records_of, variable_of,
};
use crate::commands::stop_signals::{signals, stopped};
use crate::context::Context;
use crate::failure::Failure;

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
    /// The commit that its work ended at.
    done: Option<CommitSha>,
    /// The last thing that was done in it.
    last: Option<Stage>,
    /// The files that it changed and that were judged as they were before.
    put_back: Vec<String>,
    /// What went wrong after the work, and what did not go away.
    left: Vec<String>,
    /// Why no more attempts are made after it.
    halt: Option<Failure>,
}

impl Outcome {
    /// That of an attempt whose agents never began.
    const fn without_agents(end: End, halt: Option<Failure>) -> Self {
        Self {
            ended: Ended {
                end,
                took: Duration::ZERO,
                price: Price::Known(Money::from_micros(0)),
            },
            done: None,
            last: None,
            put_back: Vec::new(),
            left: Vec::new(),
            halt,
        }
    }
}

impl<'a> Maker<'a> {
    /// Whoever makes those of `prepared`, which is known as `name`, until `stop` is raised.
    pub(super) fn new(
        prepared: &'a Prepared,
        name: &str,
        stop: Arc<AtomicBool>,
        ctx: &'a Context,
    ) -> Self {
        Self {
            rooms: Rooms::of(&prepared.checkout, name),
            prepared,
            stop,
            ctx,
        }
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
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
            same(inputs, &self.prepared.inputs()?)?;
            let Some(attempt) = comparison.begin().cloned() else {
                return Ok(Halt::NoMoney);
            };
            let ended = self.make(&attempt, inputs, journal)?;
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
    fn make(
        &self,
        attempt: &Attempt,
        inputs: &Inputs,
        journal: &Journal,
    ) -> Result<Ended, Failure> {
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
        let work = self.work_and_judge(way, (ItemId(place), task), &mut made, journal);
        let mut outcome = match work {
            Ok(outcome) => outcome,
            // Nothing of it was spent, so it is made again.
            Err(NotMade::NotBegun(_)) if self.is_stopped() => {
                Outcome::without_agents(End::Stopped, Some(stopped()))
            }
            Err(NotMade::NotBegun(failure)) => {
                let left = vec![failure.message.clone()];
                Outcome {
                    left,
                    ..Outcome::without_agents(End::Stopped, Some(failure))
                }
            }
            // What it spent is not known, and it counts by its limit as long as it has no end. Its
            // trees stay for whoever goes on with the comparison and cleans up after them.
            Err(NotMade::BrokenOff(failure)) => return Err(failure),
        };
        // The next attempt could read there what this one did.
        if let Err(failure) = self.rooms.clear() {
            outcome.left.push(failure.message.clone());
            outcome.halt.get_or_insert(failure);
        }
        if outcome.ended.end != End::Stopped
            && let Err(failure) = self.unchanged_since(inputs)
        {
            // Nobody knows by which of them it was made and judged.
            outcome.left.push(failure.message.clone());
            outcome.ended.end = End::Stopped;
            outcome.halt.get_or_insert(failure);
        }
        self.write_down(made, &outcome, journal)?;
        match outcome.halt {
            Some(halt) => Err(halt),
            None => Ok(outcome.ended),
        }
    }

    /// Nothing that the comparison is made from may have become unlike `inputs`.
    pub(super) fn unchanged_since(&self, inputs: &Inputs) -> Result<(), Failure> {
        unchanged(inputs, &self.prepared.inputs()?)
    }

    /// Writes the `outcome` of the attempt `made` into `journal`, and says it to the person.
    fn write_down(
        &self,
        mut made: Made,
        outcome: &Outcome,
        journal: &Journal,
    ) -> Result<(), Failure> {
        made.done.clone_from(&outcome.done);
        made.last = outcome.last;
        made.put_back.clone_from(&outcome.put_back);
        made.left.clone_from(&outcome.left);
        made.attempt.ended = Some(outcome.ended.clone());
        journal.write_made(&made)?;
        let number = made.attempt.number;
        for left in &made.left {
            let left = plain_line(left);
            self.ctx.printer.warn(&format!("Attempt {number}: {left}"));
        }
        let ended = ended_in_short(&outcome.ended);
        self.ctx.printer.note(&format!("attempt {number} {ended}"));
        Ok(())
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
        let repository = room.repository();
        let before = match self.begin(way, task, &repository) {
            Ok(before) => before,
            Err(error) if error.is_lasting() => {
                let why = error.to_string();
                let end = End::Environment { why };
                return Ok(Outcome::without_agents(end, None));
            }
            Err(error) => return Err(NotMade::NotBegun(self.cannot_begin(way, task, &error))),
        };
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
            && let Err(error) = (self.prepared.source).write_patch(
                &repository,
                &before,
                done,
                &journal.patch(number),
            )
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
            done: attempted.done,
            last,
            put_back,
            left: attempted.left,
            halt: None,
        })
    }

    fn judged(
        &self,
        key: &RunKey,
        work: &ToJudge<'_>,
        task: &Task,
        room: &PartRoom,
        folder: &Path,
    ) -> Result<Judged, Failure> {
        // The agents could write into their own.
        let surrounded = surroundings(self.ctx, work.repository, folder)?;
        let records = folder.join("outputs");
        Ok(self.with_judge(key, &surrounded, |judge| {
            judge.judge(work, &task.known.accept, room.for_the_judge(&records))
        }))
    }

    /// Lets `ask` ask a judge whose commands have the environment of `surrounded`.
    pub(super) fn with_judge<T>(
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
            clean_up: &|commands, place| {
                // The signal that ended the checks may not end these, and the next one does.
                let (stop, _heard) = signals();
                checker(stop).clean_up(commands, place, CLEAN_UP_TIME)
            },
            owner: Owner::run(key),
        })
    }

    /// Makes the repository at `place` that an attempt at `task` by `way` begins in.
    pub(super) fn begin(
        &self,
        way: &Way,
        task: &Task,
        place: &Path,
    ) -> Result<CommitSha, RepositoryError> {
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
        source.bring_copied(place, &way.settings.copy, PROJECT, time, &self.stop)?;
        Ok(before)
    }

    pub(super) fn cannot_begin(&self, way: &Way, task: &Task, error: &RepositoryError) -> Failure {
        if self.is_stopped() {
            return stopped();
        }
        let mut failure = no_repository(error);
        failure.message = format!(
            "The configuration {} cannot begin with the task {}: {}",
            way.name(),
            task.known.name,
            failure.message
        );
        failure
    }

    /// Clears away what a process left that was cut off: its last attempt, or its look at the
    /// tasks.
    ///
    /// # Errors
    /// A [`Failure`] when something of it stays.
    pub(super) fn clear_away(&self, journal: &Journal) -> Result<(), Failure> {
        if !self.rooms.dir().is_dir() {
            return Ok(());
        }
        match journal.attempts()?.last().map(|made| &made.attempt) {
            Some(last) if last.ended.is_none() => self.clean_up_attempt(last, journal)?,
            Some(_) => {}
            None => self.clean_up_look(&journal.key_of_the_look()?, &journal.of_the_look())?,
        }
        self.rooms.clear()
    }

    /// Cleans up after the trees of the `cut_off` attempt.
    fn clean_up_attempt(&self, cut_off: &Attempt, journal: &Journal) -> Result<(), Failure> {
        let number = cut_off.number;
        let warn = |left: &str| {
            let warning = format!("Attempt {number}: {left}.");
            self.ctx.printer.warn(&warning);
        };
        let key = journal.key().of_part(&number.to_string())?;
        let room = self.rooms.room(&number.to_string());
        let folder = journal.of_attempt(number).join("cut-off");
        let surrounded = surroundings(self.ctx, &room.repository(), &folder)?;
        let clean_up = |tree: &Path, settings: &RunSettings, records: &Path| {
            for left in clean_up_left(&key, tree, settings, records, &folder, &surrounded) {
                warn(&left);
            }
        };
        let judged = room.for_the_judge(&folder).judged();
        clean_up(&judged, &self.prepared.shared, &folder);
        // What the attempt was lent stands in the journal that it kept itself. One whose repository names no
        // project yet was lent nothing.
        let own = surroundings(self.ctx, &room.repository(), &journal.of_attempt(number))?;
        let records = records_of(&key, &own).unwrap_or_else(|_| folder.clone());
        let name = &cut_off.slot.configuration;
        match self.prepared.way(name) {
            Some(way) => clean_up(&room.tree(&key), &way.settings, &records),
            None => warn(&format!(
                "nothing cleaned up after its work, because the file has no configuration {name} any more"
            )),
        }
        Ok(())
    }
}
