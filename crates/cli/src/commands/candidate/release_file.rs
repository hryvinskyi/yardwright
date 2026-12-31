//! The file of the repository that says how changes are joined, checked and published.

use std::fs;
use std::io::ErrorKind;

use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_run_local::{ReleaseFile, ReleaseScenario};

use crate::failure::Failure;

/// What the file of the repository says of the candidate called `name`.
pub(super) fn scenario_called(name: &str, dirs: &GitDirs) -> Result<ReleaseScenario, Failure> {
    let path = own_dir(&plain(dirs.common_dir())).join(ReleaseFile::NAME);
    let shown = path.display();
    let text = fs::read_to_string(&path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            return Failure::config(
                "no_release_file",
                format!(
                    "There is no {shown}. It says what changes are joined to and which commands check them."
                ),
            );
        }
        Failure::config(
            "release_file_unreadable",
            format!("{shown} cannot be read: {error}."),
        )
    })?;
    let file = ReleaseFile::parse(&text).map_err(|error| {
        Failure::config(
            "invalid_release_file",
            format!("{shown} is not valid: {error}"),
        )
    })?;
    file.named(name).cloned().ok_or_else(|| {
        let names: Vec<&str> = file.names().collect();
        Failure::config(
            "no_such_candidate",
            format!(
                "{shown} has no candidate {name}. It has: {}.",
                names.join(", ")
            ),
        )
    })
}
