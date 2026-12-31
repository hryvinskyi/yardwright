//! `yw compare`: the same tasks done by several configurations of agents. How attempts are ordered
//! and counted lives in `yw-comparison`, and the work with git and the project's commands in
//! `yw-run-local`.

mod ends;
mod inputs;
mod journal;
mod listing;
mod looking;
mod making;
mod reading;
mod record;
mod report;
mod rooms;
mod surroundings;
mod wording;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use yw_comparison::{Fitness, Name};
use yw_run::RunKey;

use self::inputs::{same, whole};
use self::journal::{Journal, Journals, Key};
use self::listing::Kept;
use self::making::{Halt, Maker};
use self::reading::{Prepared, checkout_around, file_of};
use self::record::{Begun, Compared, LookedAt, Made, VERSION};
use self::report::{Shown, looked_at};
use self::rooms::Rooms;
use self::wording::{counted, dollars, listed};
use crate::cli::{CompareCommand, ComparedArgs, OneComparisonArgs, RunComparisonArgs};
use crate::commands::consent::agreed;
use crate::commands::kept::{Alone, clear, key_of};
use crate::commands::stop_signals::signals;
use crate::context::Context;
use crate::failure::Failure;

/// Runs `yw compare`.
///
/// # Errors
/// The [`Failure`] that stopped it.
pub fn run(command: CompareCommand, ctx: &Context) -> Result<(), Failure> {
    match command {
        CompareCommand::Check(args) => check(&args, ctx),
        CompareCommand::Run(args) => begin(&args, ctx),
        CompareCommand::Resume(args) => resume(&args, ctx),
        CompareCommand::Show(args) => {
            let journals = Journals::of(ctx)?;
            let journal = journals.beginning_with(&args.key)?;
            show(&journal, &journals, journal.is_under_way(), ctx)
        }
        CompareCommand::List => {
            let kept = Kept::of(&Journals::of(ctx)?);
            ctx.printer.show(&kept, || kept.text());
            Ok(())
        }
        CompareCommand::Delete(args) => delete(&args, ctx),
    }
}

/// What `yw compare check` answers.
#[derive(Serialize)]
struct Checked<'a> {
    file: &'a Path,
    title: &'a str,
    configurations: &'a [Compared],
    tasks: &'a BTreeMap<Name, Fitness>,
}

fn check(args: &ComparedArgs, ctx: &Context) -> Result<(), Failure> {
    let (prepared, folder) = prepare(&args.comparison, ctx)?;
    whole(&prepared.inputs()?)?;
    let name = format!("look-{}", key_of(&prepared.file));
    let key = RunKey::parse(&name)
        .map_err(|error| Failure::config("comparison_impossible", format!("{error}.")))?;
    let (stop, _heard) = signals();
    let maker = Maker::new(&prepared, &name, stop, ctx);
    let _alone = alone_in(&folder)?;
    let tasks = maker.look(&key, &folder)?;
    let compared = compared(&prepared);
    let checked = Checked {
        file: &prepared.file,
        title: prepared.title.as_str(),
        configurations: &compared,
        tasks: &tasks,
    };
    ctx.printer.show(&checked, || {
        let agreement = what_it_takes(&prepared, &compared);
        format!("{agreement}\n\n{}", looked_at(tasks.iter()))
    });
    let is_unfit = |fitness: &Fitness| matches!(fitness, Fitness::Unfit { .. });
    let unfit: Vec<_> = tasks.iter().filter(|(_, one)| is_unfit(one)).collect();
    if unfit.is_empty() {
        return Ok(());
    }
    let names = listed(unfit.iter().map(|(name, _)| name));
    let message = format!("These tasks would be left out of the comparison: {names}.");
    Err(Failure::refused("tasks_left_out", message).after_answer())
}

fn begin(args: &RunComparisonArgs, ctx: &Context) -> Result<(), Failure> {
    let (prepared, _) = prepare(&args.compared.comparison, ctx)?;
    let inputs = prepared.inputs()?;
    whole(&inputs)?;
    let compared = compared(&prepared);
    agreed(&what_it_takes(&prepared, &compared), args.yes, ctx)?;
    let journals = Journals::of(ctx)?;
    let journal = journals.new_one();
    let _alone = journal.alone()?;
    let begun = Begun::now(journal.key().clone(), &prepared, inputs);
    journal.write_begun(&begun)?;
    ctx.printer
        .note(&format!("comparison {} begins", begun.key));
    let (stop, _heard) = signals();
    let maker = Maker::new(&prepared, begun.key.as_str(), stop, ctx);
    go_on(&maker, &begun, &journal, &journals)
}

fn resume(args: &OneComparisonArgs, ctx: &Context) -> Result<(), Failure> {
    let journals = Journals::of(ctx)?;
    let journal = journals.beginning_with(&args.key)?;
    let _alone = journal.alone()?;
    let begun = journal.begun()?;
    let mut there = ctx.clone();
    there.cwd.clone_from(&begun.checkout);
    let (prepared, _) = prepare(&begun.file.to_string_lossy(), &there)
        .map_err(|failure| with_what_stands(failure, &begun))?;
    let (stop, _heard) = signals();
    let maker = Maker::new(&prepared, begun.key.as_str(), stop, &there);
    // Whatever becomes of the comparison, what its last process left goes away.
    maker
        .clear_away(&journal)
        .map_err(|failure| with_what_stands(failure, &begun))?;
    same(&begun.inputs, &prepared.inputs()?)?;
    go_on(&maker, &begun, &journal, &journals)
}

/// `failure`, which keeps yw from cleaning up after the comparison that was `begun`, with where its
/// work stands when there is any.
fn with_what_stands(mut failure: Failure, begun: &Begun) -> Failure {
    let rooms = Rooms::of(&begun.checkout, begun.key.as_str());
    if rooms.dir().is_dir() {
        failure.message = format!(
            "{} The work that was cut off still stands in {}, with whatever was started for it, and yw compare \
             delete runs no clean_up.",
            failure.message,
            rooms.dir().display()
        );
    }
    failure
}

/// Looks at the tasks unless that was done, makes the attempts that are still asked for, and shows
/// what came of all.
fn go_on(
    maker: &Maker<'_>,
    begun: &Begun,
    journal: &Journal,
    journals: &Journals,
) -> Result<(), Failure> {
    let halt = make_attempts(maker, begun, journal);
    let halt = halt.map_err(|failure| failure.followed_by(&way_on(&begun.key)))?;
    show(journal, journals, false, maker.ctx)?;
    match halt {
        Halt::Done | Halt::NoMoney => Ok(()),
        Halt::NoTasks => {
            let message = "Nothing was compared: every task was left out. The report says why.";
            Err(Failure::refused("tasks_left_out", message).after_answer())
        }
        Halt::NoVerdicts => {
            let message = "No more attempts are made for now: the last ones, as many as there are \
                           configurations, all ended without a verdict. The report says why.";
            let failure = Failure::unreachable("attempts_without_verdict", message);
            Err(failure.followed_by(&way_on(&begun.key)).after_answer())
        }
    }
}

fn way_on(key: &Key) -> String {
    format!(
        "yw compare resume {key} goes on with it, and yw compare show {key} says what it has shown."
    )
}

fn make_attempts(maker: &Maker<'_>, begun: &Begun, journal: &Journal) -> Result<Halt, Failure> {
    let looked_at = match journal.looked_at()? {
        Some(looked_at) => looked_at,
        None => {
            let tasks = maker.look(&journal.key_of_the_look()?, &journal.of_the_look())?;
            // Nobody looks at the tasks again, so what was found has to be true of those that the
            // comparison began with.
            maker.unchanged_since(&begun.inputs)?;
            for (task, fitness) in &tasks {
                if let Fitness::Unfit { why } = fitness {
                    maker
                        .ctx
                        .printer
                        .warn(&format!("The task {task} is left out: {why}."));
                }
            }
            let looked_at = LookedAt {
                version: VERSION,
                tasks,
            };
            journal.write_looked_at(&looked_at)?;
            looked_at
        }
    };
    let mut comparison = journal.comparison(begun, looked_at, &journal.attempts()?)?;
    maker.go_on(&mut comparison, &begun.inputs, journal)
}

/// Shows what came of the comparison that `journal` keeps, counted anew from its attempts. It can
/// be `under_way` meanwhile.
fn show(
    journal: &Journal,
    journals: &Journals,
    under_way: bool,
    ctx: &Context,
) -> Result<(), Failure> {
    let begun = journal.begun()?;
    let looked_at = journal.looked_at()?.ok_or_else(|| {
        let refused = |message| Failure::refused("comparison_not_begun", message);
        if under_way {
            return refused("Its tasks are being looked at now, so it has nothing to show yet.");
        }
        refused("Nobody has looked at its tasks to the end yet, so it has nothing to show.")
            .followed_by(&format!("yw compare resume {} goes on with it.", begun.key))
    })?;
    let made: Vec<Made> = journal.attempts()?;
    let comparison = journal.comparison(&begun, looked_at, &made)?;
    let others = journals.all();
    let others: Vec<Begun> = others.iter().filter_map(|one| one.read().ok()).collect();
    let shown = Shown::of(&begun, &made, &comparison, journal, under_way, &others);
    ctx.printer.show(&shown, || shown.text());
    Ok(())
}

#[derive(Serialize)]
struct Deleted<'a> {
    deleted: &'a Key,
}

fn delete(args: &OneComparisonArgs, ctx: &Context) -> Result<(), Failure> {
    let journal = Journals::of(ctx)?.beginning_with(&args.key)?;
    let _alone = journal.alone()?;
    let key = journal.key();
    match journal.begun_unless_broken()? {
        Some(begun) => Rooms::of(&begun.checkout, key.as_str()).clear()?,
        None => clear_beside(key, ctx)?,
    }
    journal.remove().map_err(|error| {
        let message = format!("{} cannot be deleted: {error}.", journal.dir().display());
        Failure::config("comparison_not_deleted", message)
    })?;
    ctx.printer.show(&Deleted { deleted: key }, || {
        format!("Nothing is kept of comparison {key} any more.")
    });
    Ok(())
}

/// Clears the rooms of the comparison `key`, of which nobody can read any more which checkout it
/// was made for: those beside the one that `ctx` is in.
fn clear_beside(key: &Key, ctx: &Context) -> Result<(), Failure> {
    let here = checkout_around(ctx).ok();
    let here = here.map(|dirs| Rooms::of(dirs.work_tree(), key.as_str()));
    if let Some(rooms) = here.filter(|rooms| rooms.dir().is_dir()) {
        return rooms.clear();
    }
    ctx.printer.warn(&format!(
        "Which checkout comparison {key} was made for cannot be read. If it was cut off, a folder \
         compare-{key} stands beside that checkout, among the trees of its runs: delete it by hand."
    ));
    Ok(())
}

/// Reads the comparison `named`, and answers the folder that belongs to looks at it too.
fn prepare(named: &str, ctx: &Context) -> Result<(Prepared, PathBuf), Failure> {
    let file = file_of(named, ctx)?;
    let folder = Journals::of(ctx)?.look_at(&file);
    Ok((Prepared::read(file, &folder, ctx)?, folder))
}

/// Has this process be the only one that looks in `folder`, where nothing is left of what earlier
/// looks printed.
fn alone_in(folder: &Path) -> Result<Alone, Failure> {
    let alone = Alone::in_dir(folder).map_err(|error| journal::not_kept(&error))?;
    let alone = alone.ok_or_else(|| {
        let message = "Another process looks at this comparison. Wait for it, or stop it.";
        Failure::refused("comparison_runs", message)
    })?;
    clear(&folder.join("outputs")).map_err(|error| journal::not_kept(&error))?;
    Ok(alone)
}

fn compared(prepared: &Prepared) -> Vec<Compared> {
    let planned = prepared.plan.configurations().iter();
    let planned = planned.zip(&prepared.ways);
    planned.map(|(one, way)| Compared::of(one, way)).collect()
}

/// What a person has to know of `prepared` before its agents begin.
fn what_it_takes(prepared: &Prepared, configurations: &[Compared]) -> String {
    let plan = &prepared.plan;
    let names = listed(configurations.iter().map(|one| &one.name));
    let mut lines = vec![
        format!("{}: {}", prepared.title, names),
        format!(
            "{}: {}, done {} by each of the {} configurations.",
            counted(plan.slots().count(), "attempt", "attempts"),
            counted(plan.tasks().len(), "task", "tasks"),
            counted(
                plan.turns().try_into().unwrap_or(usize::MAX),
                "time",
                "times"
            ),
            configurations.len()
        ),
        format!(
            "All attempts together may cost {}. One begins only when all that it may cost is left.",
            dollars(plan.budget())
        ),
    ];
    for one in configurations.iter().filter(|one| !one.unpriced.is_empty()) {
        lines.push(format!(
            "The budget does not hold back {} in {}: it does not tell what its work costs.",
            listed(&one.unpriced),
            one.name
        ));
    }
    let all = |of: fn(&Compared) -> Vec<String>| {
        let names: BTreeSet<String> = configurations.iter().flat_map(of).collect();
        listed(names)
    };
    // The commands that judge the work have those of the shared settings.
    let mut variables: BTreeSet<String> = prepared.shared.variables.iter().cloned().collect();
    variables.extend(
        configurations
            .iter()
            .flat_map(|one| one.variables.iter().cloned()),
    );
    let variables = listed(variables);
    if !variables.is_empty() {
        lines.push(format!(
            "Its agents and commands are given these variables: {variables}."
        ));
    }
    let outside = all(|one| one.outside.iter().cloned().collect());
    if !outside.is_empty() {
        lines.push(format!("These may write outside an attempt: {outside}."));
    }
    let not_run = all(|one| one.not_run.clone());
    if !not_run.is_empty() {
        lines.push(format!(
            "An attempt ends before the push, so these are not run: {not_run}."
        ));
    }
    lines.push(
        "Agents and commands work as you: they can read what you can, this checkout too."
            .to_owned(),
    );
    lines.join("\n")
}
