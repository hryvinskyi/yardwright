//! `yw extension`: an extension as its author tries it. It asks no server and reads no settings of a project.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{self, Path};
use std::process::ExitCode;
use std::time::Duration;

use yw_domain::run::story::plain_line;
use yw_extension::{ExtensionId, Operation, Settings};
use yw_extension_host::{Barred, Installed, NotInstalled};
use yw_run_local::{CallByHand, ExtensionRefused, NotCalled, WorkByHand};

mod came;
mod described;
mod on_cases;

use self::came::Came;
use self::described::Described;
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
            let known = [
                Operation::Check,
                Operation::Discover,
                Operation::Publish,
                Operation::Published,
                Operation::Provide,
                Operation::Execute,
                Operation::Release,
            ];
            let names = installed.operations();
            if !known.iter().any(|known| names.contains(known.name())) {
                let known = known.map(Operation::name).join(", ");
                return Err(unfit(&format!(
                    "the manifest names nothing under operations that this yw asks for; it asks for: {known}"
                )));
            }
            let described = Described::of(&installed);
            printer.show(&described, || described.text());
            Ok(ExitCode::SUCCESS)
        }
        ExtensionCommand::Call(args) => call(args, env, printer),
        ExtensionCommand::Test(args) => on_cases::test(args, env, printer),
    }
}

/// What is `named`, by the identifier of a check that is built in or by the path of a manifest, and can do
/// these `operations`. It does not lie in the `barred` folders.
pub(super) fn found(
    named: &Path,
    operations: &[Operation],
    barred: &Barred,
) -> Result<Installed, Failure> {
    let finder = finder();
    let id = named.to_str().map(str::to_owned).map(ExtensionId::try_from);
    if let Some(Ok(id)) = id
        && finder.is_own(&id)
    {
        let does_all = |installed: Installed| {
            let mut wanted = operations.iter();
            let missing = wanted.find(|one| !installed.operations().contains(one.name()));
            missing.map_or(Ok(installed), |one| Err(NotInstalled::DoesNot(*one)))
        };
        match finder.built_in(&id, barred).and_then(does_all) {
            Ok(installed) => return Ok(installed),
            // The name of a file can begin as such an identifier does.
            Err(NotInstalled::NotBuiltIn(_)) if named.is_file() => {}
            Err(why) => return Err(unfit(&format!("the check '{id}' cannot be used: {why}"))),
        }
    }
    let manifest = path::absolute(named).map_err(|error| unfit(&error.to_string()))?;
    let found = finder.find(&manifest, operations, barred);
    found.map_err(|why| unfit(&ExtensionRefused::Unfit { manifest, why }.to_string()))
}

pub(super) fn unfit(why: &str) -> Failure {
    Failure::config("extension_unfit", sentence(why))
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
    tell_errors(installed.id().as_str(), &came.errors, printer);
    printer.show(&came, || came.text());
    Ok(came.end().exit_code())
}

/// Shows a person the `errors` that the extension `id` printed beside its answer. Whoever reads the answer as
/// JSON finds them there.
pub(super) fn tell_errors(id: &str, errors: &str, printer: Printer) {
    if printer.is_json() || errors.is_empty() {
        return;
    }
    printer.note(&format!("{id} printed this beside its answer:"));
    for line in errors.lines() {
        eprintln!("  {}", plain_line(line));
    }
}

pub(super) fn not_called(why: &NotCalled) -> Failure {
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
