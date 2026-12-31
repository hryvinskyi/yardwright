//! The `yw` command-line binary and its composition root: it reads the environment once, takes
//! each older `DIBS_<X>` for an unset `YW_<X>`, builds the client from it, runs one command, and
//! exits `0` when it succeeded, `1` when the service refused, `2` for a usage or configuration
//! error, `3` when the server, or the host process of `yw secret`, could not be reached, or when a
//! person stopped it. A command that runs another program exits with that program's status.
//! `yw extension call` and `yw extension test` end with `1` when the work or the extension is not as
//! it has to be, and a call without a verdict with `4`.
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

#[cfg(unix)]
mod built_in;
mod cli;
mod commands;
mod context;
mod failure;
mod git;
mod guard;
mod hosts;
mod mcp;
mod old_names;
mod output;
mod release;
mod shell_words;

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::IsTerminal;
use std::process::ExitCode;
use std::time::Instant;

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches};
use tokio::runtime;
use yw_client::ClientOptions;
#[cfg(windows)]
use yw_client::update::install;
use yw_domain::config_names;
use yw_domain::program;

use crate::cli::{Cli, Command, Invocation};
use crate::context::Context;
use crate::failure::Failure;
use crate::old_names::{OldNames, add_own_name, started_as};
use crate::output::Printer;

/// The variable that turns on diagnostic logging to standard error (`debug`, `info`, …).
const LOG_VAR: &str = "YW_LOG";

fn main() -> ExitCode {
    let started = Instant::now();
    let running = std::env::current_exe().ok();
    // Windows cannot delete a running executable, so a self-update renames it aside. By now it does not run.
    #[cfg(windows)]
    if let Some(running) = &running {
        install::remove_previous(running);
    }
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
        old_names.add_own_name(said);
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
                context(env, printer, ClientOptions::default())
                    .and_then(|ctx| commands::doctor::reset_state(args.yes, &ctx))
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
        #[cfg(unix)]
        Invocation::Init(args) => {
            old_names.to_person(printer);
            let done = context(env, printer, ClientOptions::default())
                .and_then(|ctx| commands::init::init(&args, &ctx));
            return finish(done, printer);
        }
        #[cfg(not(unix))]
        Invocation::Init(_) => {
            return finish(Err(commands::not_here("yw init")), printer);
        }
        #[cfg(unix)]
        Invocation::Extension(command) => {
            old_names.to_person(printer);
            let ended = commands::extension::run(&command, &env, printer);
            return ended.unwrap_or_else(|failure| finish(Err(failure), printer));
        }
        #[cfg(not(unix))]
        Invocation::Extension(_) => {
            return finish(Err(commands::not_here("yw extension")), printer);
        }
        #[cfg(unix)]
        Invocation::ExtensionHost(args) => {
            old_names.to_log();
            let ended = commands::extension_host::host(&args.call, &env);
            return ended.unwrap_or_else(|failure| finish(Err(failure), printer));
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

fn run(command: Command, env: HashMap<String, String>, printer: Printer) -> Result<(), Failure> {
    let off = guard::switched_off(env.get(guard::OFF_VAR).map(String::as_str));
    let reports_after = command.reports_after(off);
    let options = command.client_options();
    let ctx = context(env, printer, options)?;
    let runtime = runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::config("no_runtime", "The command could not start its runtime."))?;
    let result = runtime.block_on(commands::run(command, &ctx));
    if reports_after {
        commands::sync::report_later(&ctx);
    }
    result
}

/// What a command works with.
fn context(
    env: HashMap<String, String>,
    printer: Printer,
    options: ClientOptions,
) -> Result<Context, Failure> {
    let cwd = std::env::current_dir()
        .map_err(|_| Failure::config("no_directory", "The current directory cannot be read."))?;
    Ok(Context::new(env, cwd, printer, options))
}
