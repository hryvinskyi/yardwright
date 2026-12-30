//! The programs outside that a person allowed on this machine to answer questions of code: the settings
//! that name them, and how one is started and spoken to.

mod allow;
mod contract;
mod file;
#[cfg_attr(not(unix), path = "adapters/no_group.rs")]
mod group;
mod host;
mod listing;
#[cfg(test)]
#[cfg(unix)]
mod plays;
mod process;
mod server;
mod settings;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use yw_client::git_dirs::GitDirs;
use yw_code_graph::ports::AdapterHost;

use crate::cli::AdapterCommand;
use crate::commands::secret_input::StandardInput;
use crate::failure::Failure;
use crate::output::Printer;

pub use group::Groups;

/// The settings of the repository that holds a directory; none outside of every repository.
fn settings_of(directory: &Path) -> Option<PathBuf> {
    GitDirs::around(directory).map(|dirs| settings::path_of(&dirs))
}

/// The programs for the checkout that holds a directory; none when no settings name any. They are started
/// into `groups`.
///
/// # Errors
/// A [`Failure`] when the settings cannot be used.
pub(super) fn host(
    directory: &Path,
    env: &HashMap<String, String>,
    groups: &Arc<Groups>,
) -> Result<Option<Box<dyn AdapterHost>>, Failure> {
    let Some(file) = settings_of(directory) else {
        return Ok(None);
    };
    let entries = settings::read(&file)?;
    if entries.is_empty() {
        return Ok(None);
    }
    let host = host::ProcessHost::new(entries, env.clone(), Arc::clone(groups));
    Ok(Some(Box::new(host)))
}

/// Lists the programs, or allows one.
///
/// # Errors
/// A [`Failure`] when the settings cannot be used or the program is not allowed.
pub(super) fn run(
    command: Option<AdapterCommand>,
    directory: &Path,
    env: &HashMap<String, String>,
    groups: &Arc<Groups>,
    printer: Printer,
) -> Result<(), Failure> {
    let dirs = GitDirs::around(directory)
        .ok_or_else(|| Failure::config("no_repository", "This directory is in no Git checkout."))?;
    let file = settings::path_of(&dirs);
    match command {
        None => {
            let list = listing::Listing::of(&file, &settings::read(&file)?);
            printer.show_foreign(&list, || list.told());
        }
        Some(AdapterCommand::Allow(wanted)) => {
            let place = allow::Place {
                file: &file,
                root: dirs.work_tree(),
                env,
                groups,
            };
            let mut input = StandardInput::new(&|key| env.get(key).cloned());
            let mut say = |text: &str| eprintln!("{text}");
            let allowed = allow::allow(wanted, &place, &mut input, &mut say)?;
            printer.show_foreign(&allowed, || allowed.told());
        }
    }
    Ok(())
}
