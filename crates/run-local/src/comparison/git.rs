//! Git in the repositories of a comparison.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use super::repository::RepositoryError;
use crate::trees::git_command;

/// What of the caller's environment would lead git to another repository or bring settings along.
const LEADS_ELSEWHERE: [&str; 18] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DEFAULT_REF_FORMAT",
    "GIT_DIR",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NAMESPACE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_QUARANTINE_PATH",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_TEMPLATE_DIR",
    "GIT_WORK_TREE",
];

/// Git in `dir`, whatever repository the caller is told of by its environment.
pub(super) fn git_in(dir: &Path) -> Command {
    let mut command = git_command(dir);
    for variable in LEADS_ELSEWHERE {
        command.env_remove(variable);
    }
    command.stdin(Stdio::null());
    command
}

/// What git prints for `arguments` in `dir`, without the line's end. The first of them is the
/// command.
pub(super) fn git<A: AsRef<OsStr>>(
    dir: &Path,
    arguments: impl IntoIterator<Item = A>,
) -> Result<String, RepositoryError> {
    let mut command = git_in(dir);
    let mut named = String::new();
    for argument in arguments {
        if named.is_empty() {
            named = argument.as_ref().to_string_lossy().into_owned();
        }
        command.arg(argument);
    }
    Ok(answered(&named, command.output()?)?.trim_end().to_owned())
}

/// What git printed for its `command`.
pub(super) fn answered(command: &str, output: Output) -> Result<String, RepositoryError> {
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(RepositoryError::Refused {
        command: command.to_owned(),
        said: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}
