//! The `yw-server` binary: serves when given no command, and runs the operator's commands on its
//! database otherwise. Every command reads its configuration from the environment, read once and
//! with each older `DIBS_<X>` taken for an unset `YW_<X>`; a configuration it refuses exits with
//! status 2 and a sentence naming the variable at fault, and a command that refuses or fails exits
//! with status 1.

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

use std::process::ExitCode;

use clap::Parser;

use yw_domain::config_names::resolve;
use yw_server::cli::Cli;
use yw_server::commands::run;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code();
            if error.print().is_err() {
                eprintln!("yw-server: the command line is not valid.");
            }
            return ExitCode::from(u8::try_from(code).unwrap_or(2));
        }
    };
    let names = resolve(
        std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect(),
    );
    run(
        cli,
        |var| names.variables.get(var).cloned(),
        &names.read_in_place,
        &names.ignored,
    )
    .await
}
