//! `yw doctor --reset-state`: a fresh start for what yw remembers of a project on this computer. It
//! clears what the server can be asked for again, and only while nobody works with it.

use serde::Serialize;

use yw_client::credentials::CredentialKey;
use yw_client::server_url::ServerUrl;
use yw_client::state::StateDir;
use yw_domain::project::ProjectSlug;

use crate::commands::at_rest::{at_rest, unusable};
use crate::commands::consent::agreed;
use crate::context::Context;
use crate::failure::Failure;
use crate::guard::{edits, report};

/// What hooks counted for the project's reports, by the names it is kept under. The server has none of it
/// but what a heartbeat brought there.
const UNTOLD: [&str; 2] = [report::NAME, edits::NAME];

#[derive(Serialize)]
struct Answer<'a> {
    server: &'a ServerUrl,
    project: &'a ProjectSlug,
}

/// Clears what yw remembers of the project of the current directory, once the person agrees.
///
/// # Errors
/// `no_checkout`; `state_in_use`, which names who works with it; `not_agreed`; the file system's failure.
pub fn reset_state(is_agreed: bool, ctx: &Context) -> Result<(), Failure> {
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
    drop(at_rest(&state, ctx)?);
    let question = format!(
        "This clears what yw remembers of the project {project} on {server}, for every checkout of it on this computer: the settings, claims and messages it keeps so as not to ask the server each time, and which message each agent's session was shown. yw asks the server again, and an agent may be shown a message twice. Your sign-in, your runs, the worktrees and run.toml stay, and so does what yw counted here for the project's reports."
    );
    agreed(&question, is_agreed, ctx)?;
    let nobody_works = at_rest(&state, ctx)?;
    state
        .forget(&UNTOLD)
        .map_err(|error| unusable(&error.to_string()))?;
    drop(nobody_works);
    ctx.printer.show(&Answer { server, project }, || {
        format!("What yw remembered of the project {project} is cleared.")
    });
    Ok(())
}
