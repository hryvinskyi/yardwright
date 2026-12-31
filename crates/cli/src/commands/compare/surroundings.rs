//! What surrounds the work of a comparison in place of the person's own yw: no server, no token,
//! and a state directory that nothing else uses.

use std::collections::HashMap;
use std::path::Path;

use yw_client::checkout::{FILE_NAME, OLDER_FILE_NAME};
use yw_run_local::{ProjectFile, RunSettings, WorktreeMode};

use crate::commands::kept::private_dir;
use crate::context::Context;
use crate::failure::Failure;
use crate::hosts::OPTED_IN_BY;

/// The file of the project that the work finds in its tree. Its server is nowhere, and no token is
/// kept for it.
pub(super) const PROJECT: ProjectFile<'static> = ProjectFile {
    names: &[FILE_NAME, OLDER_FILE_NAME],
    text: "server = \"http://127.0.0.1:9\"\nproject = \"compared\"\n",
};

/// What the variables begin with that yw itself reads, its token among them.
const OF_YW: [&str; 2] = ["YW_", "DIBS_"];

/// The branch that the repository of an attempt is on.
const BASE: &str = "main";

fn is_of_yw(variable: &str) -> bool {
    OF_YW
        .iter()
        .any(|beginning| variable.starts_with(beginning))
}

/// `ctx` as work in the `repository` has it: without the variables of the person's own yw, and with
/// yw's directories in `folder`, which are made.
///
/// # Errors
/// A [`Failure`] when they cannot be made.
pub(super) fn surroundings(
    ctx: &Context,
    repository: &Path,
    folder: &Path,
) -> Result<Context, Failure> {
    let own = ctx.env().iter();
    let own = own.filter(|(name, _)| !is_of_yw(name) || name.as_str() == OPTED_IN_BY);
    let mut env: HashMap<String, String> = own
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    for (variable, name) in [("YW_CONFIG_DIR", "config"), ("YW_STATE_DIR", "state")] {
        let dir = folder.join(name);
        private_dir(&dir).map_err(|error| {
            let message = format!("{} cannot be made: {error}.", dir.display());
            Failure::config("comparison_not_kept", message)
        })?;
        let place = dir.to_str().ok_or_else(|| {
            let message = format!("The path {} is no UTF-8.", dir.display());
            Failure::config("comparison_not_kept", message)
        })?;
        env.insert(variable.to_owned(), place.to_owned());
    }
    let repository = repository.to_owned();
    Ok(Context::new(
        env,
        repository,
        ctx.printer,
        ctx.client_options(),
    ))
}

/// The `settings` of a configuration for work in a repository that was made for it. The variables
/// of yw stay with the person, and so does the file of the project, also where the settings name
/// them.
pub(super) fn in_an_attempt(settings: &RunSettings) -> RunSettings {
    let mut settings = settings.clone();
    BASE.clone_into(&mut settings.base);
    settings.worktree = WorktreeMode::Standalone;
    settings.variables.retain(|name| !is_of_yw(name));
    settings.copy.retain(|path| {
        let name = path.parts().last();
        name.is_none_or(|name| !PROJECT.names.contains(&name))
    });
    settings
}

#[cfg(test)]
#[path = "surroundings_tests.rs"]
mod tests;
