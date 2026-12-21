//! `yw run`: a work item handed to agents on this machine, from its tree and its claim to the pull
//! request a person decides on. The run's rules live in `yw-run`, the work on this machine in
//! `yw-run-local`; this command reads the item and the settings, tells the server what the run
//! holds and how it ended, and keeps the run's journal.

#[cfg(unix)]
pub(super) mod diagnostics;
#[cfg(unix)]
mod journal;
#[cfg(unix)]
mod reconcile;
#[cfg(unix)]
mod work;

use std::collections::HashMap;

use crate::cli::RunArgs;
use crate::context::Context;
use crate::failure::Failure;

/// Runs `yw run`.
///
/// # Errors
/// The [`Failure`] that stopped it.
#[cfg(unix)]
pub async fn run(args: RunArgs, ctx: &Context) -> Result<(), Failure> {
    use crate::cli::RunAction;
    match args.action {
        Some(RunAction::Preflight) => {
            let report = diagnostics::inspect(&ctx.cwd, ctx.env());
            ctx.printer.show(&report, || report.text());
            Ok(())
        }
        Some(RunAction::Status) => work::status(ctx).await,
        Some(RunAction::Reconcile { run }) => reconcile::run(&run, ctx).await,
        Some(RunAction::Resume { run }) => work::resume(&run, ctx).await,
        Some(RunAction::Stop { run }) => work::stop(&run, ctx).await,
        Some(RunAction::Log { run }) => work::log(&run, ctx),
        Some(RunAction::Answer { run, answer }) => work::answer(&run, answer, ctx).await,
        None => {
            let key = args.key.ok_or_else(|| {
                Failure::config(
                    "invalid_arguments",
                    "Name the work item to run: yw run <item>.",
                )
            })?;
            work::start(&key, args.areas, args.related, ctx).await
        }
    }
}

/// Leaves the sign that yw's hooks ran, for the run the hook's environment names, when it names
/// one: a run whose agent worked without it ends, since nothing kept the agent out of the areas
/// others hold.
#[cfg(unix)]
pub fn hooks_ran(env: &HashMap<String, String>) {
    use yw_client::locations::Locations;
    use yw_client::private_file::Principal;
    use yw_run::RunKey;
    use yw_run_local::RUN_VAR;
    let Some(key) = env.get(RUN_VAR).and_then(|key| RunKey::parse(key).ok()) else {
        return;
    };
    let lookup = |name: &str| env.get(name).cloned();
    let Ok(locations) = Locations::from_env(&lookup) else {
        return;
    };
    let principal = Principal::from_env(&lookup);
    for journal in journal::Journal::all_under(locations.state_dir(), &key, principal) {
        if let Err(error) = journal.hooks_ran() {
            tracing::debug!(error = %error, "the sign that the hooks ran could not be left");
        }
    }
}

/// Runs no run: on this system there is none.
#[cfg(not(unix))]
pub fn hooks_ran(_env: &HashMap<String, String>) {}

/// Runs `yw run`: on this system there is none.
///
/// # Errors
/// Always: runs end their agents by the signals of macOS and Linux.
#[cfg(not(unix))]
pub async fn run(_args: RunArgs, _ctx: &Context) -> Result<(), Failure> {
    Err(Failure::config(
        "unsupported",
        "yw run works on macOS and Linux.",
    ))
}
