//! `yw extension`: an extension as its author tries it. It asks no server and reads no settings of a project.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{self, Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use serde::Serialize;
use yw_domain::run::story::plain_line;
use yw_extension::{
    CheckAnswer, ExtensionId, Finding, Operation, Settings, SettingsSchema, Verdict,
};
use yw_extension_host::{Barred, Called, Installed, MadeOf};
use yw_run_local::{CallByHand, ExtensionRefused, JudgedByHand, NotCalled, WorkByHand};

mod on_cases;

use super::stop_signals::signals;
use crate::built_in::finder;
use crate::cli::{CallExtensionArgs, ExtensionCommand};
use crate::failure::{Failure, sentence};
use crate::output::Printer;

/// Does what `command` says. What the process ends with.
///
/// # Errors
/// A [`Failure`] when the extension cannot be plugged in or is not called.
pub fn run(
    command: &ExtensionCommand,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<ExitCode, Failure> {
    match command {
        ExtensionCommand::Check(one) => {
            let installed = found(&one.extension, &[], &Barred::default())?;
            let described = Described::of(&installed);
            printer.show(&described, || described.text());
            Ok(ExitCode::SUCCESS)
        }
        ExtensionCommand::Call(args) => call(args, env, printer),
        ExtensionCommand::Test(args) => on_cases::test(args, env, printer),
    }
}

/// What is `named` by its identifier when it is built in, and else by the path of its manifest.
fn found(named: &Path, operations: &[Operation], barred: &Barred) -> Result<Installed, Failure> {
    let finder = finder();
    let id = named.to_str().map(str::to_owned).map(ExtensionId::try_from);
    if let Some(Ok(id)) = id
        && finder.is_own(&id)
    {
        let found = finder.built_in(&id);
        return found.map_err(|why| unfit(&format!("the check '{id}' cannot be used: {why}")));
    }
    let manifest = path::absolute(named).map_err(|error| unfit(&error.to_string()))?;
    let found = finder.find(&manifest, operations, barred);
    found.map_err(|why| unfit(&ExtensionRefused::Unfit { manifest, why }.to_string()))
}

fn unfit(why: &str) -> Failure {
    Failure::config("extension_unfit", sentence(why))
}

/// An extension as it says itself what it is.
#[derive(Serialize)]
struct Described<'a> {
    id: &'a str,
    version: &'a str,
    made_as: MadeAs,
    /// The version of the calls by which yw speaks to it.
    protocol: u32,
    operations: Vec<&'a str>,
    settings: &'a SettingsSchema,
    variables: Vec<&'a str>,
    /// The memory it may have, in MiB, when yw holds it to one.
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_mib: Option<u32>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum MadeAs {
    Program,
    Module,
    BuiltIn,
}

impl<'a> Described<'a> {
    fn of(installed: &'a Installed) -> Self {
        Self {
            id: installed.id().as_str(),
            version: installed.version().as_str(),
            made_as: match installed.pin().made_of {
                MadeOf::Program { .. } => MadeAs::Program,
                MadeOf::Module { .. } => MadeAs::Module,
                MadeOf::BuiltIn => MadeAs::BuiltIn,
            },
            protocol: installed.protocol().number(),
            operations: installed.operations().iter().map(String::as_str).collect(),
            settings: installed.settings(),
            variables: installed.variables().iter().map(String::as_str).collect(),
            memory_mib: installed.memory_mib(),
        }
    }

    fn text(&self) -> String {
        let held = match (self.made_as, self.memory_mib) {
            (MadeAs::Program, _) => {
                "It is a program, and can do on this machine whatever you can. yw ends it when its time is \
                 up, with all that it started."
                    .to_owned()
            }
            (MadeAs::Module, memory) => format!(
                "It is a WebAssembly module. It reads the tree with the work and the list of its files, and \
                 reaches nothing else.{}",
                memory.map_or_else(String::new, |mib| format!(" It may use {mib} MiB of memory."))
            ),
            (MadeAs::BuiltIn, _) => "It is built into this yw.".to_owned(),
        };
        let mut lines = vec![
            format!("{} {} can be plugged in.", self.id, self.version),
            held,
            format!("Operations: {}", shown(&self.operations)),
            format!("Protocol: {}", self.protocol),
        ];
        let settings = self.settings.rules().map(|(name, rule)| {
            let need = if rule.required { ", needed" } else { "" };
            format!("  {}: {}{need}", plain_line(name), rule.r#type)
        });
        let settings: Vec<String> = settings.collect();
        if settings.is_empty() {
            lines.push("Settings: none".to_owned());
        } else {
            lines.push("Settings:".to_owned());
            lines.extend(settings);
        }
        lines.push(format!("Variables: {}", shown(&self.variables)));
        lines.join("\n")
    }
}

fn shown(names: &[&str]) -> String {
    if names.is_empty() {
        return "none".to_owned();
    }
    let names: Vec<String> = names.iter().copied().map(plain_line).collect();
    names.join(", ")
}

/// Has an extension judge the work, and tells what came of it.
fn call(
    args: &CallExtensionArgs,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<ExitCode, Failure> {
    let work = WorkByHand::at(&args.tree).map_err(|why| not_called(&why))?;
    let installed = found(&args.one.extension, &[Operation::Check], work.barred())?;
    let settings = args.settings.as_deref().map(settings_in).transpose()?;
    if let Some(new) = work.new_files() {
        printer.note(&format!(
            "These files are new and in no commit, so they are not among those to judge: {new}."
        ));
    }
    let terminal = |name: &str| env.get(name).map(OsString::from);
    let (stop, _heard) = signals();
    let by = CallByHand {
        check: installed.id().as_str(),
        settings: &settings.unwrap_or_default(),
        time: Duration::from_secs(args.seconds),
        keep: args.keep.as_deref(),
        terminal: &terminal,
        stop: &stop,
    };
    let judged = work
        .judge(&installed, &by)
        .map_err(|why| not_called(&why))?;
    let came = Came::of(&installed, &work, judged, args);
    if !printer.is_json() && !came.errors.is_empty() {
        printer.note("The extension printed this beside its answer:");
        for line in came.errors.lines() {
            eprintln!("  {}", plain_line(line));
        }
    }
    printer.show(&came, || came.text());
    Ok(came.end().exit_code())
}

fn not_called(why: &NotCalled) -> Failure {
    Failure::config("extension_not_called", sentence(&why.to_string()))
}

/// The settings that the `file` holds.
fn settings_in(file: &Path) -> Result<Settings, Failure> {
    let unread = |why: String| {
        Failure::config(
            "settings_unread",
            sentence(&format!(
                "the settings in {} cannot be read: {why}",
                file.display()
            )),
        )
    };
    let text = fs::read_to_string(file).map_err(|error| unread(error.to_string()))?;
    toml::from_str(&text).map_err(|error| {
        let before = text.bytes().take(error.span().unwrap_or_default().start);
        let line = before.filter(|byte| *byte == b'\n').count() + 1;
        unread(format!("line {line}: {}", error.message()))
    })
}

/// What came of a call.
#[derive(Serialize)]
struct Came {
    extension: String,
    version: String,
    commit: String,
    outcome: Outcome,
    /// What the extension looked at, when it says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    covered: Option<String>,
    findings: Vec<Finding>,
    /// Why there is no verdict, when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// The beginning of what the extension printed beside its answer.
    errors: String,
    /// The folder with the files of the call, when they stay.
    #[serde(skip_serializing_if = "Option::is_none")]
    kept: Option<PathBuf>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Passed,
    Violated,
    Incomplete,
    Broken,
    Asks,
    /// It gave no answer that the protocol knows.
    Failed,
    OutOfTime,
    Stopped,
    /// The work was not the same any more afterwards.
    WorkChanged,
}

/// What the exit status of a call says.
#[derive(Clone, Copy)]
enum Judgement {
    Passed,
    Violated,
    NoVerdict,
}

impl Judgement {
    fn exit_code(self) -> ExitCode {
        ExitCode::from(match self {
            Self::Passed => 0,
            Self::Violated => 1,
            Self::NoVerdict => 4,
        })
    }
}

impl Came {
    fn of(
        installed: &Installed,
        work: &WorkByHand,
        judged: JudgedByHand,
        args: &CallExtensionArgs,
    ) -> Self {
        let mut came = Self {
            extension: installed.id().to_string(),
            version: installed.version().to_string(),
            commit: work.commit().to_string(),
            outcome: Outcome::WorkChanged,
            covered: None,
            findings: Vec::new(),
            reason: None,
            errors: judged.errors,
            kept: args.keep.clone(),
        };
        if !judged.is_unchanged {
            return came;
        }
        let (outcome, reason) = match judged.called {
            Called::Answered(CheckAnswer { verdict }) => match verdict {
                Verdict::Passed { covered } => {
                    came.covered = Some(covered);
                    (Outcome::Passed, None)
                }
                Verdict::Violated { covered, findings } => {
                    came.covered = Some(covered);
                    came.findings = findings;
                    (Outcome::Violated, None)
                }
                Verdict::Incomplete(reason) => (Outcome::Incomplete, Some(reason)),
                Verdict::Broken(reason) => (Outcome::Broken, Some(reason)),
                Verdict::Asks(question) => (Outcome::Asks, Some(question)),
            },
            Called::Failed(fault) => (Outcome::Failed, Some(fault.to_string())),
            Called::OutOfTime => (Outcome::OutOfTime, None),
            Called::Stopped => (Outcome::Stopped, None),
        };
        came.outcome = outcome;
        came.reason = reason;
        came
    }

    const fn end(&self) -> Judgement {
        match self.outcome {
            Outcome::Passed => Judgement::Passed,
            Outcome::Violated => Judgement::Violated,
            Outcome::Incomplete
            | Outcome::Broken
            | Outcome::Asks
            | Outcome::Failed
            | Outcome::OutOfTime
            | Outcome::Stopped
            | Outcome::WorkChanged => Judgement::NoVerdict,
        }
    }

    fn text(&self) -> String {
        let reason = plain_line(self.reason.as_deref().unwrap_or_default());
        let said = match self.outcome {
            Outcome::Passed => "the work keeps its rules".to_owned(),
            Outcome::Violated => "the work breaks its rules in the places above".to_owned(),
            Outcome::Incomplete => {
                format!("there is no verdict, as it had too little to judge by: {reason}")
            }
            Outcome::Broken => format!("there is no verdict, as it says that it failed: {reason}"),
            Outcome::Asks => {
                format!("there is no verdict before a person has decided this: {reason}")
            }
            Outcome::Failed => format!("there is no verdict, as it failed: {reason}"),
            Outcome::OutOfTime => {
                "there is no verdict, as it was ended when its time was up".to_owned()
            }
            Outcome::Stopped => "there is no verdict, as it was stopped".to_owned(),
            Outcome::WorkChanged => {
                "its answer does not count, as the work was changed during the call. An extension only \
                 reads the work"
                    .to_owned()
            }
        };
        let mut lines: Vec<String> = self.findings.iter().map(place_and_rule).collect();
        let who = format!("{} {}", self.extension, self.version);
        let end = if said.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        lines.push(format!("{who}: {said}{end}"));
        if let Some(covered) = &self.covered {
            lines.push(format!("It covered: {}", plain_line(covered)));
        }
        lines.push(format!("Commit: {}", self.commit));
        if let Some(kept) = &self.kept {
            lines.push(format!("The files of the call are in {}", kept.display()));
        }
        lines.join("\n")
    }
}

fn place_and_rule(finding: &Finding) -> String {
    let line = finding
        .line
        .map_or_else(String::new, |line| format!(":{line}"));
    format!(
        "{}{line}: {} ({})",
        plain_line(&finding.file),
        plain_line(&finding.text),
        plain_line(&finding.rule)
    )
}
