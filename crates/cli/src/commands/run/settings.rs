//! The files that say how the runs of a repository work here, found, read and checked for whatever is to
//! work by them.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_client::worktree_pool::read_settings;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::setup::{TemplateText, TemplateTextError, TemplateUse};
use yw_run_local::{
    CommandsFile, Pipelines, RunFile, RunSettings, SettingsError, WorktreeMode, remakes_merges,
};

use crate::failure::Failure;

/// Whether runs in the trees of a pool have one.
///
/// # Errors
/// A [`Failure`] when they are to work in one and there is none.
pub(super) fn require_pool(dirs: &GitDirs, mode: WorktreeMode) -> Result<(), Failure> {
    if mode == WorktreeMode::Pool
        && read_settings(dirs, &main_of(dirs)?)
            .map_err(|_| missing_pool())?
            .is_none()
    {
        return Err(missing_pool());
    }
    Ok(())
}

/// The main work tree of the repository, beside which its runs work.
///
/// # Errors
/// A [`Failure`] when it has none.
pub(super) fn main_of(dirs: &GitDirs) -> Result<PathBuf, Failure> {
    dirs.main_work_tree().ok_or_else(|| {
        Failure::refused(
            "no_main_work_tree",
            "Runs work beside the main work tree of a repository, and this one has none: it is bare, or its git \
             directory lies somewhere else. Make an ordinary clone and run yw there.",
        )
    })
}

/// That runs are to work in a pool and there is none to be used.
pub(super) fn missing_pool() -> Failure {
    Failure::refused(
        "run_pool_unavailable",
        "This run requires a configured worktree pool. Check yw worktree list and the pool settings.",
    )
}

/// What is told elsewhere of run settings that cannot be read. Why can repeat them.
pub(super) const NO_SETTINGS: &str = "The run settings of this checkout cannot be used.";

/// The code of the failure that a checkout has no run settings yet.
pub(in crate::commands) const NONE_YET: &str = "no_run_settings";

/// The run file of the repository, for work that is to follow all of it: refused where this
/// machine's Git cannot do what it asks.
pub(super) fn usable_file(dirs: &GitDirs) -> Result<RunFile, Failure> {
    let file = run_file(dirs)?;
    if needs_merges(&file) {
        able_git()?;
    }
    Ok(file)
}

/// Whether runs by `file` make the forge's merges again.
pub(super) fn needs_merges(file: &RunFile) -> bool {
    file.settings.ci.as_ref().is_some_and(|ci| ci.bring_in_base)
}

/// Asks this machine's Git whether it can make the forge's merges again.
///
/// # Errors
/// A [`Failure`] when it cannot.
pub(super) fn able_git() -> Result<(), Failure> {
    if remakes_merges().is_ok_and(|able| able) {
        return Ok(());
    }
    Err(Failure::config(
        "git_too_old",
        "bring_in_base needs Git 2.41 or newer: the run makes the forge's merge again to compare it.",
    ))
}

fn invalid(path: &Path, error: &SettingsError) -> Failure {
    Failure::config(
        "invalid_run_settings",
        format!("{} is not valid: {error}", path.display()),
    )
    .telling(NO_SETTINGS)
}

/// Where the run file of the repository is.
pub(super) fn path_of_settings(dirs: &GitDirs) -> PathBuf {
    own_dir(&plain(dirs.common_dir())).join(RunFile::NAME)
}

/// The pipelines that the run `file` of the repository leads a run to that starts.
///
/// # Errors
/// A [`Failure`] when what the file says of them cannot be used.
pub(super) fn pipelines<'f>(dirs: &GitDirs, file: &'f RunFile) -> Result<&'f Pipelines, Failure> {
    file.pipelines()
        .map_err(|error| invalid(&path_of_settings(dirs), error))
}

/// The commands by the run settings of the repository; `None` where it has none.
///
/// # Errors
/// A [`Failure`] when they cannot be read, and when no run could follow them.
pub(super) fn commands_file(dirs: &GitDirs) -> Result<Option<CommandsFile>, Failure> {
    let path = path_of_settings(dirs);
    let Some(text) = text_of(&path)? else {
        return Ok(None);
    };
    let file = CommandsFile::read(text).map_err(|error| invalid(&path, &error))?;
    Ok(Some(file))
}

/// The text of the run settings at `path`; `None` where there are none.
///
/// # Errors
/// A [`Failure`] when they are there and cannot be read.
pub(super) fn text_of(path: &Path) -> Result<Option<String>, Failure> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Failure::config(
            "unreadable_run_settings",
            "The run settings could not be read.",
        )),
    }
}

/// The run file of the repository as it reads now. What it says of pipelines can be unfit still:
/// [`pipelines`] says so.
pub(in crate::commands) fn run_file(dirs: &GitDirs) -> Result<RunFile, Failure> {
    let path = path_of_settings(dirs);
    let text = text_of(&path)?.ok_or_else(|| {
        Failure::config(
            NONE_YET,
            format!(
                "{} does not exist. Run yw init in the checkout to have it written for you. Or name at least \
                 the check that says whether the work holds yourself:\n\n\
                 [[run.checks]]\nname = \"tests\"\ncommand = \"<what tests this project>\"",
                path.display()
            ),
        )
    })?;
    let mut file = RunFile::parse(&text).map_err(|error| invalid(&path, &error))?;
    if read_settings(dirs, &main_of(dirs)?)
        .map_err(|_| missing_pool())?
        .is_some()
    {
        file.settings.worktree = WorktreeMode::Pool;
    }
    Ok(file)
}

/// The template that the person keeps here for the pull requests of runs by `file`; `None` when those
/// fill another or none.
///
/// # Errors
/// A [`Failure`] when they are to fill it and there is none to read.
pub(super) fn own_template(
    dirs: &GitDirs,
    file: &RunFile,
) -> Result<Option<TemplateText>, Failure> {
    if file.template() != TemplateUse::Own {
        return Ok(None);
    }
    let path = path_of_settings(dirs).with_file_name(RunFile::OWN_TEMPLATE);
    let refused = |why: &str| {
        let path = path.display();
        Failure::config(
            "no_pull_request_template",
            format!(
                "The run settings say template = \"own\", and {path} {why}. Write the headings of your pull requests there, or set template to true or false."
            ),
        )
        .telling("The run settings of this checkout name a template of its own that cannot be read.")
    };
    match read_template(&path) {
        Ok(Some(text)) => Ok(Some(text)),
        Ok(None) => Err(refused("does not exist")),
        Err(why) => Err(refused(&why)),
    }
}

/// The template at `path`; `None` when nothing is there, and why it cannot be used otherwise.
pub(super) fn read_template(path: &Path) -> Result<Option<TemplateText>, String> {
    let unread = |_| "could not be read".to_owned();
    let about = match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        about => about.map_err(unread)?,
    };
    if !about.is_file() {
        return Err("is a link or no file".to_owned());
    }
    // One that is longer is refused by its size, before any of it is read.
    if about.len() > 2 * TemplateText::MAX_BYTES as u64 {
        return Err(format!("is no template: {TemplateTextError}"));
    }
    let text = fs::read_to_string(path).map_err(unread)?;
    let text = TemplateText::parse(&text).map_err(|error| format!("is no template: {error}"))?;
    Ok(Some(text))
}

/// How a run works by `file` with the agents of `profile`; with those of every run when none is
/// named.
pub(super) fn chosen(
    file: &RunFile,
    profile: Option<&ProfileName>,
) -> Result<RunSettings, Failure> {
    let Some(name) = profile else {
        return Ok(file.settings.clone());
    };
    file.with(name).ok_or_else(|| unknown_profile(file, name))
}

/// That `file` has no profile `name`, and which ones it has.
pub(super) fn unknown_profile(file: &RunFile, name: &ProfileName) -> Failure {
    let known: Vec<&str> = file.profiles().map(ProfileName::as_str).collect();
    let known = if known.is_empty() {
        "They name none.".to_owned()
    } else {
        format!("They name {}.", known.join(", "))
    };
    Failure::config(
        "unknown_run_profile",
        format!("The run settings here name no profile {name}. {known}"),
    )
}
