//! `yw compare`: the same tasks done by several configurations of agents. How attempts are ordered
//! and counted lives in `yw-comparison`, and the work with git and the project's commands in
//! `yw-run-local`.

mod ends;
mod inputs;
mod journal;
mod listing;
mod making;
mod reading;
mod record;
mod report;
mod surroundings;
mod wording;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use yw_comparison::{Fitness, Name};
use yw_run::RunKey;

use self::journal::{Journal, Journals, Key};
use self::listing::Kept;
use self::making::{Halt, Maker, Rooms, unchanged, write_looked_at};
use self::reading::{Prepared, file_of};
use self::record::{Begun, Compared, Made};
use self::report::{Shown, looked_at};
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
            show(&journals.beginning_with(&args.key)?, &journals, ctx)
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
    // It says of every program and file whether it can be used.
    prepared.inputs()?;
    let name = format!("look-{}", key_of(&prepared.file));
    let key = RunKey::parse(&name)
        .map_err(|error| Failure::config("comparison_impossible", format!("{error}.")))?;
    let (stop, _heard) = signals();
    let maker = Maker {
        rooms: Rooms::of(&prepared.checkout, &name),
        prepared: &prepared,
        stop,
        ctx,
    };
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
    let compared = compared(&prepared);
    agreed(&what_it_takes(&prepared, &compared), args.yes, ctx)?;
    let journals = Journals::of(ctx)?;
    let journal = journals.new_one();
    let _alone = journal.alone()?;
    let begun = Begun::now(journal.key().clone(), &prepared, inputs);
    journal.write_begun(&begun)?;
    ctx.printer
        .note(&format!("comparison {} begins", begun.key));
    go_on(&prepared, &begun, &journal, &journals, ctx)
}

fn resume(args: &OneComparisonArgs, ctx: &Context) -> Result<(), Failure> {
    let journals = Journals::of(ctx)?;
    let journal = journals.beginning_with(&args.key)?;
    let _alone = journal.alone()?;
    let begun = journal.begun()?;
    let mut there = ctx.clone();
    there.cwd.clone_from(&begun.checkout);
    let (prepared, _) = prepare(&begun.file.to_string_lossy(), &there)?;
    unchanged(&begun.inputs, &prepared.inputs()?)?;
    go_on(&prepared, &begun, &journal, &journals, &there)
}

/// Looks at the tasks unless that was done, makes the attempts that are still asked for, and shows
/// what came of all.
fn go_on(
    prepared: &Prepared,
    begun: &Begun,
    journal: &Journal,
    journals: &Journals,
    ctx: &Context,
) -> Result<(), Failure> {
    let (stop, _heard) = signals();
    let maker = Maker {
        rooms: Rooms::of(&prepared.checkout, begun.key.as_str()),
        prepared,
        stop,
        ctx,
    };
    let halt = make_attempts(&maker, begun, journal);
    let halt = halt.map_err(|failure| failure.followed_by(&way_on(&begun.key)))?;
    show(journal, journals, ctx)?;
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
    let made = journal.attempts()?;
    maker.clear_away(&made, journal)?;
    let looked_at = match journal.looked_at()? {
        Some(looked_at) => looked_at,
        None => {
            let key = begun.key.of_part("look")?;
            let tasks = maker.look(&key, &journal.of_the_look())?;
            for (task, fitness) in &tasks {
                if let Fitness::Unfit { why } = fitness {
                    maker
                        .ctx
                        .printer
                        .warn(&format!("The task {task} is left out: {why}."));
                }
            }
            write_looked_at(journal, tasks)?
        }
    };
    let mut comparison = journal.comparison(begun, looked_at, &made)?;
    maker.go_on(&mut comparison, &begun.inputs, journal)
}

/// Shows what came of the comparison that `journal` keeps, counted anew from its attempts.
fn show(journal: &Journal, journals: &Journals, ctx: &Context) -> Result<(), Failure> {
    let begun = journal.begun()?;
    let looked_at = journal.looked_at()?.ok_or_else(|| {
        let message = "Nobody has looked at its tasks to the end yet, so it has nothing to show.";
        Failure::refused("comparison_not_begun", message)
            .followed_by(&format!("yw compare resume {} goes on with it.", begun.key))
    })?;
    let made: Vec<Made> = journal.attempts()?;
    let comparison = journal.comparison(&begun, looked_at, &made)?;
    let others = journals.all();
    let others: Vec<Begun> = others.iter().filter_map(|one| one.read().ok()).collect();
    let shown = Shown::of(&begun, &made, &comparison, journal, &others);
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
    if let Ok(begun) = journal.read() {
        Rooms::of(&begun.checkout, key.as_str()).clear()?;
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

/// Reads the comparison `named`, and answers the folder that belongs to looks at it too.
fn prepare(named: &str, ctx: &Context) -> Result<(Prepared, PathBuf), Failure> {
    let file = file_of(named, ctx)?;
    let folder = Journals::of(ctx)?.look_at(&file);
    Ok((Prepared::read(file, &folder, ctx)?, folder))
}

fn alone_in(folder: &Path) -> Result<Alone, Failure> {
    clear(&folder.join("outputs")).map_err(|error| journal::not_kept(&error))?;
    let alone = Alone::in_dir(folder).map_err(|error| journal::not_kept(&error))?;
    alone.ok_or_else(|| {
        let message = "Another process looks at this comparison. Wait for it, or stop it.";
        Failure::refused("comparison_runs", message)
    })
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
    let variables = all(|one| one.variables.iter().cloned().collect());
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
