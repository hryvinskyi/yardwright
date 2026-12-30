//! `yw doctor --reset-state`: a fresh start for what yw remembers of a project on this computer. It
//! clears what the server can be asked for again, and only while nobody works with it.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use yw_client::credentials::CredentialKey;
use yw_client::server_url::ServerUrl;
use yw_client::state::{NotHeld, StateDir};
use yw_domain::project::ProjectSlug;

use crate::cli::SyncArgs;
use crate::commands::consent::agreed;
use crate::commands::sync::sync;
use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::guard::{edits, report};

/// How long the work of other yw processes is waited for. A sync and a hook are done in that time; a
/// listener is not.
const PATIENCE: Duration = Duration::from_secs(3);

/// Whose lock is held, by the start of its file's name, and what that person or program is doing.
const AT_WORK: [(&str, &str); 5] = [
    (
        "run-listen-",
        "yw run listen works in a checkout of this project",
    ),
    (
        "worktree-",
        "a worktree of this project's pools is being prepared, reset or stopped",
    ),
    ("take-", "a worktree of this project's pools is being taken"),
    ("sync", "yw sync works for this project"),
    (
        "delivery-",
        "an agent's session is being shown its messages",
    ),
];

#[derive(Serialize)]
struct Answer<'a> {
    server: &'a ServerUrl,
    project: &'a ProjectSlug,
    /// Whether counts for the project's reports were cleared before the server had them.
    lost_counts: bool,
}

/// Clears what yw remembers of the project of the current directory, once the person agrees.
///
/// # Errors
/// `no_checkout`; `state_in_use`, which names who works with it; `not_agreed`; the file system's failure.
pub async fn reset_state(is_agreed: bool, ctx: &Context) -> Result<(), Failure> {
    let checkout = ctx.checkout()?.ok_or_else(|| {
        Failure::config(
            "no_checkout",
            "No .yw.toml was found here or above in this repository; run yw doctor --reset-state inside a checkout.",
        )
    })?;
    let key = CredentialKey {
        server: checkout.config().server.clone(),
        project: checkout.config().project.clone(),
    };
    let state = StateDir::new(ctx.locations()?.state_dir(), &key);
    let CredentialKey { server, project } = &key;
    while_nobody_works(&state, ctx, || Ok(()))?;
    let unsent = send_counts(&state, ctx).await;
    let mut question = format!(
        "This clears what yw remembers of the project {project} on {server}, for every checkout of it on this computer: the settings, claims and messages it keeps so as not to ask the server each time, and which message each agent's session was shown. yw asks the server again, and an agent may be shown a message twice. Your sign-in, your runs, the worktrees and run.toml stay."
    );
    if let Some(why) = &unsent {
        question.push_str(&format!(
            "\nWhat yw counted here for the project's reports and could not send is lost too: {why}"
        ));
    }
    agreed(&question, is_agreed, ctx)?;
    while_nobody_works(&state, ctx, || {
        state.forget().map_err(|error| unusable(&error.to_string()))
    })?;
    let answer = Answer {
        server,
        project,
        lost_counts: unsent.is_some(),
    };
    ctx.printer.show(&answer, || {
        format!("What yw remembered of the project {project} is cleared.")
    });
    Ok(())
}

/// Does `what` while no other yw process works with the project's state.
fn while_nobody_works(
    state: &StateDir,
    ctx: &Context,
    what: impl FnOnce() -> Result<(), Failure>,
) -> Result<(), Failure> {
    if let Some(run) = run_at_work(state, ctx) {
        return Err(in_use(&run));
    }
    let _all = state
        .hold_all_locks(PATIENCE)
        .map_err(|error| match error {
            NotHeld::ByAnother(lock) => in_use(&who_holds(&lock)),
            NotHeld::Unusable(error) => unusable(&error.to_string()),
        })?;
    what()
}

#[cfg(unix)]
fn run_at_work(state: &StateDir, ctx: &Context) -> Option<String> {
    crate::commands::run::diagnostics::at_work(state.runs(), ctx)
}

/// Runs work on macOS and Linux alone.
#[cfg(not(unix))]
fn run_at_work(_: &StateDir, _: &Context) -> Option<String> {
    None
}

/// Who has the lock at `path`, with the process where its file names one.
fn who_holds(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let who = AT_WORK
        .iter()
        .find(|(start, _)| name.starts_with(start))
        .map_or("another yw process works with it", |(_, who)| *who);
    let holder = fs::read_to_string(path).unwrap_or_default();
    match holder.trim().parse::<u32>() {
        Ok(process) => format!("{who} (process {process})"),
        Err(_) => who.to_owned(),
    }
}

/// Sends what hooks counted for the project's reports. Why some of it is still here afterwards, if any is.
async fn send_counts(state: &StateDir, ctx: &Context) -> Option<String> {
    let is_unsent = || report::counts_unsent(state) || edits::is_unsent(state);
    if !is_unsent() {
        return None;
    }
    let everything = SyncArgs {
        host: None,
        session: None,
        force: true,
        quiet: true,
        update: false,
        report: true,
        heartbeat_only: false,
    };
    let sent = sync(everything, ctx).await;
    is_unsent().then(|| match sent {
        Ok(()) => "the server did not take all of it.".to_owned(),
        Err(failure) => failure.message,
    })
}

fn in_use(who: &str) -> Failure {
    Failure::refused(
        "state_in_use",
        format!(
            "Nothing was cleared, because {who}. Let it end, or stop it, and run the command again."
        ),
    )
}

fn unusable(why: &str) -> Failure {
    Failure::config(
        "unusable_state",
        sentence(&format!(
            "yw's state on this computer could not be cleared: {why}"
        )),
    )
}
