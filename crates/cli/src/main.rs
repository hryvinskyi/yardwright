//! The `yw` command-line binary and its composition root: it reads the environment once, takes
//! each older `DIBS_<X>` for an unset `YW_<X>`, builds the client from it, runs one command, and
//! exits `0` when it succeeded, `1` when the service refused, `2` for a usage or configuration
//! error, `3` when the server, or the host process of `yw secret`, could not be reached. A command
//! that runs another program exits with that program's status.
//!
//! `yw hook` is the exception: it answers an agent host, and its status is the host adapter's,
//! never `2`, whatever went wrong — a command line clap refuses included.
//!
//! The program also answers to its older name, `dibs`. The name it was started by is read once,
//! here, from the file name of its first argument; `--version` and `--help` name it, and every
//! other text names `yw`. Started as `dibs` (the file the first argument names, or the first of that
//! name on the search path) with nothing under its own name beside it, the program adds itself
//! there before the command runs; a failure is one line and changes nothing else.
//!
//! The file the program runs from is found once, here, before that, and recorded for everything
//! that needs it later in the run; once the program has added itself under its own name, that file
//! is the one added.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod cli;
mod commands;
mod context;
mod failure;
mod git;
mod guard;
mod hosts;
mod mcp;
mod output;
mod release;

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches};
use tokio::runtime::{self, Runtime};
use yw_client::ClientOptions;
use yw_client::checkout::Checkout;
use yw_client::update::UpdateError;
use yw_client::update::install;
use yw_domain::config_names::{self, ConfigNames};
use yw_domain::program;

use crate::cli::{Cli, Command, Invocation};
use crate::context::Context;
use crate::failure::Failure;
use crate::output::Printer;

/// The variable that turns on diagnostic logging to standard error (`debug`, `info`, …).
const LOG_VAR: &str = "YW_LOG";

fn main() -> ExitCode {
    let started = Instant::now();
    let running = std::env::current_exe().ok();
    remove_replaced_binary(running.as_deref());
    let args: Vec<OsString> = std::env::args_os().collect();
    let started_as = started_as(&args);
    let by_older_name = started_as == program::OLDER_NAME;
    let names = config_names::resolve(
        std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect(),
    );
    let mut old_names = OldNames::of(&names);
    let env = names.variables;
    if let Some(running) = running {
        let (program_file, said) = if by_older_name {
            add_own_name(args.first(), &env, running)
        } else {
            (running, None)
        };
        old_names.notices.extend(said);
        release::record_program(program_file);
    }
    if let Some(level) = env
        .get(LOG_VAR)
        .and_then(|level| level.parse::<tracing::Level>().ok())
    {
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_max_level(level)
            .init();
    }
    let mut command = Cli::command().name(started_as);
    let parsed = command
        .try_get_matches_from_mut(&args)
        .and_then(|mut matches| {
            Cli::from_arg_matches_mut(&mut matches).map_err(|error| error.format(&mut command))
        });
    let terminal = std::io::stderr().is_terminal();
    let cli = match parsed {
        Ok(cli) => cli,
        Err(error) => {
            let shown = matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            );
            if let Some((host, event)) = commands::hook::hook_words(&args).filter(|_| !shown) {
                old_names.to_log();
                return commands::hook::hook(&host, &event, &env, started, by_older_name);
            }
            error.exit()
        }
    };
    let printer = Printer::new(cli.json, std::io::stdout().is_terminal());
    let command = match cli.command {
        Invocation::Code(command) => {
            old_names.to_person(printer);
            return finish(commands::code::run(command, &env, printer), printer);
        }
        Invocation::Ratchet(args) => {
            old_names.to_person(printer);
            return finish(commands::ratchet::ratchet(&args, printer), printer);
        }
        Invocation::Hook(hook) => {
            old_names.to_log();
            return commands::hook::hook(&hook.host, &hook.event, &env, started, by_older_name);
        }
        Invocation::Doctor(args) => {
            old_names.add_ignored_files();
            old_names.add_renamed(started_as, terminal);
            old_names.to_person(printer);
            let done = if args.reset_state {
                reset_state(args.yes, env, printer)
            } else {
                commands::doctor::doctor(&env, printer)
            };
            return finish(done, printer);
        }
        Invocation::Secret(command) => {
            old_names.add_renamed(started_as, terminal);
            old_names.to_person(printer);
            return finish(commands::secret::run(command, &env, printer), printer);
        }
        Invocation::Service(command) => command,
    };
    old_names.add_ignored_files();
    if command.speaks_to_an_agent_host() {
        old_names.to_log();
    } else {
        old_names.add_renamed(started_as, terminal);
        old_names.to_person(printer);
    }
    finish(run(command, env, printer), printer)
}

/// The exit status of a command that came to `result`, whose failure is said first.
fn finish(result: Result<(), Failure>, printer: Printer) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            printer.failure(&failure);
            failure.exit_code()
        }
    }
}

/// The name the program was started by: the file name of its first argument, without its
/// extension, when that is one of the program's names, and its own name otherwise.
fn started_as(args: &[OsString]) -> &'static str {
    args.first()
        .and_then(|first| Path::new(first).file_stem())
        .and_then(|stem| stem.to_str())
        .map_or(program::NAME, program::started_as)
}

/// Adds the program under its own name beside the `dibs` the person started, found from `first`,
/// the program's first argument, and the search path in `env`, when that carries the older name
/// alone. Answers the file the program runs from afterwards, `running` unless the own name was
/// added, and the sentence saying what the person should know: why the own name could not be
/// added, or that the older name stays a separate copy beside it.
fn add_own_name(
    first: Option<&OsString>,
    env: &HashMap<String, String>,
    running: PathBuf,
) -> (PathBuf, Option<String>) {
    let search_path = env
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
        .map(|(_, value)| value.as_str());
    let started = install::started_file(first.map(OsString::as_os_str), search_path, &running);
    let said = |error: &UpdateError| failure::sentence(&error.to_string());
    match install::add_own_name(&started, &running) {
        Ok(Some(added)) => (added.path, added.older_kept.as_ref().map(said)),
        Ok(None) => (running, None),
        Err(error) => (running, Some(said(&error))),
    }
}

/// What the older names came to, and which files are ignored: each variable read in place of an
/// unset new one, each ignored because its new one is set to another value, a checkout's
/// configuration files that another governs in place of, the program's own name that could not be
/// added beside its older one (or was, beside an older name that stays a copy), and, for a person,
/// that the program was started by its older name. It is said once per run.
struct OldNames {
    notices: Vec<String>,
}

impl OldNames {
    fn of(names: &ConfigNames) -> Self {
        let notices = names
            .read_in_place
            .iter()
            .map(ToString::to_string)
            .chain(names.ignored.iter().map(ToString::to_string))
            .collect();
        Self { notices }
    }

    /// Adds the sentences saying which configuration files the checkout of the current directory
    /// ignores, when it ignores one. A hook never adds them: there the session's brief says it.
    fn add_ignored_files(&mut self) {
        let ignored = std::env::current_dir()
            .ok()
            .and_then(|cwd| Checkout::discover(&cwd).ok().flatten())
            .and_then(|checkout| checkout.ignored_files());
        self.notices.extend(ignored);
    }

    /// Adds the sentence saying that `dibs` is now called `yw`, when the program was started by
    /// its older name and a person reads standard error (`terminal`).
    fn add_renamed(&mut self, started_as: &str, terminal: bool) {
        if terminal && started_as == program::OLDER_NAME {
            self.notices.push(
                "dibs is now called yw: run yw in its place; dibs still runs it for now."
                    .to_owned(),
            );
        }
    }

    /// Says it on standard error, to the person who runs the command.
    fn to_person(&self, printer: Printer) {
        for notice in &self.notices {
            printer.warn(notice);
        }
    }

    /// Says it in the log, where an agent host reads the command's standard streams.
    fn to_log(&self) {
        for notice in &self.notices {
            tracing::warn!("{notice}");
        }
    }
}

/// Deletes the binary a self-update renamed aside on Windows, which cannot delete a running
/// executable; on the next start it no longer runs.
#[cfg(windows)]
fn remove_replaced_binary(running: Option<&Path>) {
    if let Some(binary) = running {
        install::remove_previous(binary);
    }
}

/// Nothing is left aside where a running binary can be replaced in place.
#[cfg(not(windows))]
fn remove_replaced_binary(_running: Option<&Path>) {}

fn run(command: Command, env: HashMap<String, String>, printer: Printer) -> Result<(), Failure> {
    let off = guard::switched_off(env.get(guard::OFF_VAR).map(String::as_str));
    let reports_after = command.reports_after(off);
    let options = command.client_options();
    let (runtime, ctx) = started(env, printer, options)?;
    let result = runtime.block_on(commands::run(command, &ctx));
    if reports_after {
        commands::sync::report_later(&ctx);
    }
    result
}

fn reset_state(
    is_agreed: bool,
    env: HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let (runtime, ctx) = started(env, printer, ClientOptions::default())?;
    runtime.block_on(commands::doctor::reset_state(is_agreed, &ctx))
}

/// The runtime of a command that waits for others, and what the command works with.
fn started(
    env: HashMap<String, String>,
    printer: Printer,
    options: ClientOptions,
) -> Result<(Runtime, Context), Failure> {
    let cwd = std::env::current_dir()
        .map_err(|_| Failure::config("no_directory", "The current directory cannot be read."))?;
    let runtime = runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::config("no_runtime", "The command could not start its runtime."))?;
    Ok((runtime, Context::new(env, cwd, printer, options)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn started_by_the_older_name_where_a_person_reads_standard_error_it_says_the_program_is_now_yw()
    {
        for (started_as, terminal, said) in [
            ("dibs", true, true),
            ("dibs", false, false),
            ("yw", true, false),
        ] {
            let mut names = OldNames {
                notices: Vec::new(),
            };
            names.add_renamed(started_as, terminal);
            let renamed = names
                .notices
                .iter()
                .filter(|notice| notice.contains("dibs is now called yw"))
                .count();
            assert_eq!(
                renamed,
                usize::from(said),
                "{started_as}, terminal: {terminal}"
            );
        }
    }
}
