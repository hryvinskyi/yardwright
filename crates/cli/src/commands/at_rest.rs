//! Whether anybody works with what yw keeps of a project on this computer, for the commands that take it
//! away.

use std::fs;
use std::path::Path;
use std::time::Duration;

use yw_client::state::{AllLocks, NotHeld, StateDir};

use crate::context::Context;
use crate::failure::{Failure, sentence};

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

/// Makes sure that no other yw process works with the project's `state`, and that none begins to for as
/// long as the answer lives.
///
/// # Errors
/// `state_in_use`, which names who works with it; the file system's failure.
pub fn at_rest(state: &StateDir, ctx: &Context) -> Result<AllLocks, Failure> {
    if let Some(run) = run_at_work(state, ctx) {
        return Err(in_use(&run));
    }
    state.hold_all_locks(PATIENCE).map_err(|error| match error {
        NotHeld::ByAnother(lock) => in_use(&who_holds(&lock)),
        NotHeld::Unusable(error) => unusable(&error.to_string()),
    })
}

/// The failure of taking away what is kept on this computer.
pub fn unusable(why: &str) -> Failure {
    Failure::config(
        "unusable_state",
        sentence(&format!(
            "yw's state on this computer could not be cleared: {why}"
        )),
    )
}

fn in_use(who: &str) -> Failure {
    Failure::refused(
        "state_in_use",
        format!(
            "Nothing was taken away, because {who}. Let it end, or stop it, and run the command again."
        ),
    )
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
