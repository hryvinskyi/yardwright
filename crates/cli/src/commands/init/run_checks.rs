//! `yw init --run-checks`: whether the checks of the run settings work in this folder.

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use yw_client::git_dirs::GitDirs;
use yw_domain::run::story::{plain_line, seen_text};
use yw_run_local::{
    CameByHand, CheckByHand, CheckCommand, ChecksByHand, Environment, ExtensionCheck, ProjectCheck,
};

use super::super::consent::agreed;
use super::super::run::{run_file, run_variable};
use super::super::stop_signals::{signals, stopped};
use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::output::took;

/// How many of the last lines of a failed check are shown to a person.
const SHOWN_LINES: usize = 12;

/// The answer.
#[derive(Serialize)]
struct Tried<'a> {
    folder: PathBuf,
    checks: Vec<TriedCheck<'a>>,
    /// The checks that extensions make, which are not run here.
    skipped: Vec<Skipped<'a>>,
}

#[derive(Serialize)]
struct TriedCheck<'a> {
    name: &'a str,
    command: &'a str,
    came: Came,
    took_ms: u128,
    /// The last lines of what a failed one printed.
    #[serde(skip_serializing_if = "Option::is_none")]
    ending: Option<String>,
    /// The file with all that one printed which did not pass.
    #[serde(skip_serializing_if = "Option::is_none")]
    printed: Option<PathBuf>,
    /// Why nothing was learnt.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Came {
    Passed,
    Failed,
    OutOfTime,
    NotBegun,
    Stopped,
    NoVerdict,
}

#[derive(Serialize)]
struct Skipped<'a> {
    name: &'a str,
    extension: &'a str,
}

/// Runs the checks in the work tree around the current directory, once the person agrees or `is_agreed`.
///
/// # Errors
/// A [`Failure`] when there are none that can be run, when the person does not agree, and after the answer
/// when one of them did not pass.
pub(super) fn run_checks(is_agreed: bool, ctx: &Context) -> Result<(), Failure> {
    let dirs = GitDirs::around(&ctx.cwd).ok_or_else(|| {
        let why = "The checks of runs belong to a repository, and there is none here.";
        Failure::config("not_a_repository", why)
    })?;
    let folder = dirs.work_tree();
    let settings = run_file(&dirs)?.settings;
    let mut commands: Vec<&CheckCommand> = Vec::new();
    let mut skipped: Vec<Skipped<'_>> = Vec::new();
    for check in &settings.checks {
        match check {
            ProjectCheck::Command(command) => commands.push(command),
            ProjectCheck::Extension(check) => skipped.push(skip(check)),
        }
    }
    if commands.is_empty() {
        let why = "Every check of the run settings is made by an extension, which judges a commit. yw extension \
                   call has one judge it.";
        return Err(Failure::refused("nothing_to_run", why));
    }
    agreed(
        &about(folder.display(), &commands, &skipped),
        is_agreed,
        ctx,
    )?;

    let (stop, _heard) = signals();
    let locations = ctx.locations().ok();
    let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
    let environment = Environment::new(&own, &settings.variables);
    let time = Duration::try_from(settings.limits.time()).unwrap_or_default();
    let runner = ChecksByHand::new(folder, environment, time, stop).map_err(|error| {
        let why = format!("no place could be made for what the checks print: {error}");
        Failure::config("no_records", sentence(&why))
    })?;
    let mut checks = Vec::new();
    for command in commands {
        if runner.has_time() {
            ctx.printer.note(&format!("{} runs …", command.name));
        }
        let check = TriedCheck::of(command, runner.run(command));
        let is_stopped = check.came == Came::Stopped;
        checks.push(check);
        if is_stopped {
            break;
        }
    }
    let is_stopped = checks.iter().any(|check| check.came == Came::Stopped);
    let passed = checks.iter().all(|check| check.came == Came::Passed);
    if !passed {
        runner.keep();
    }
    let tried = Tried {
        folder: folder.to_owned(),
        checks,
        skipped,
    };
    ctx.printer.show_foreign(&tried, || tried.text());
    if is_stopped {
        Err(stopped().after_answer())
    } else if passed {
        Ok(())
    } else {
        Err(Failure::refused("not_passed", "Not every check passed.").after_answer())
    }
}

fn skip(check: &ExtensionCheck) -> Skipped<'_> {
    Skipped {
        name: &check.name,
        extension: check.extension.as_str(),
    }
}

/// What is about to be run.
fn about(
    folder: impl std::fmt::Display,
    commands: &[&CheckCommand],
    skipped: &[Skipped<'_>],
) -> String {
    let mut lines = vec![format!(
        "These checks run in {folder} as they would in a run, one after another. They run code of the project and \
         can change files there:"
    )];
    for check in commands {
        let (name, command) = (plain_line(&check.name), plain_line(&check.command));
        lines.push(format!("  {name}: {command}"));
    }
    for check in skipped {
        lines.push(format!(
            "Not among them is {}, for the extension {} judges a commit.",
            plain_line(check.name),
            check.extension
        ));
    }
    seen_text(&lines.join("\n"))
}

impl<'a> TriedCheck<'a> {
    fn of(command: &'a CheckCommand, check: CheckByHand) -> Self {
        let mut tried = Self {
            name: &command.name,
            command: &command.command,
            came: Came::Passed,
            took_ms: check.took.as_millis(),
            ending: None,
            printed: check.printed,
            why: None,
        };
        match check.came {
            CameByHand::Passed => tried.printed = None,
            CameByHand::Failed(ending) => {
                tried.came = Came::Failed;
                tried.ending = Some(ending);
            }
            CameByHand::OutOfTime => tried.came = Came::OutOfTime,
            CameByHand::NotBegun => tried.came = Came::NotBegun,
            CameByHand::Stopped => tried.came = Came::Stopped,
            CameByHand::Nothing(why) => {
                tried.came = Came::NoVerdict;
                tried.why = Some(why);
            }
        }
        tried
    }
}

impl Tried<'_> {
    fn text(&self) -> String {
        let lines: Vec<String> = self.checks.iter().map(line).collect();
        seen_text(&lines.join("\n"))
    }
}

fn line(check: &TriedCheck<'_>) -> String {
    let name = plain_line(check.name);
    let took = took(Duration::from_millis(
        u64::try_from(check.took_ms).unwrap_or(u64::MAX),
    ));
    let mut said = match check.came {
        Came::Passed => format!("{name} passed, {took}."),
        Came::Failed => format!("{name} failed, {took}."),
        Came::OutOfTime => {
            format!(
                "{name} did not end within the time that a run has for all of its work, {took}."
            )
        }
        Came::NotBegun => {
            format!("{name} was not run: the time that a run has for all of its work was over.")
        }
        Came::Stopped => format!("{name} was stopped."),
        Came::NoVerdict => format!("{name} says nothing of the work."),
    };
    if let Some(ending) = &check.ending {
        let lines: Vec<&str> = ending.lines().collect();
        let last = lines.iter().skip(lines.len().saturating_sub(SHOWN_LINES));
        let last = last.map(|line| format!("\n    {}", plain_line(line)));
        said.extend(last);
    }
    if let Some(why) = &check.why {
        said.push_str(&format!(" {}", sentence(&plain_line(why))));
    } else if let Some(printed) = &check.printed {
        said.push_str(&format!("\n  All that it printed: {}", printed.display()));
    }
    said
}
