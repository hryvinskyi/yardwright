//! The file of the repository that says how changes are joined, checked and published.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::PathBuf;

use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_run_local::{ReleaseError, ReleaseFile, ReleaseScenario};

use crate::failure::Failure;

/// Why nothing is known of the ways to join changes.
pub(super) enum NoScenarios {
    /// There is no such file.
    NoFile,
    /// It cannot be read.
    Unreadable(io::Error),
    /// It is not valid.
    Invalid(ReleaseError),
}

/// Where the file of the repository is.
fn place(dirs: &GitDirs) -> PathBuf {
    own_dir(&plain(dirs.common_dir())).join(ReleaseFile::NAME)
}

/// What the file of the repository says.
pub(super) fn read(dirs: &GitDirs) -> Result<ReleaseFile, NoScenarios> {
    let text = fs::read_to_string(place(dirs)).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            NoScenarios::NoFile
        } else {
            NoScenarios::Unreadable(error)
        }
    })?;
    ReleaseFile::parse(&text).map_err(NoScenarios::Invalid)
}

/// What the file of the repository says of the candidate called `name`.
pub(super) fn scenario_called(name: &str, dirs: &GitDirs) -> Result<ReleaseScenario, Failure> {
    let path = place(dirs);
    let shown = path.display();
    let file = read(dirs).map_err(|none| match none {
        NoScenarios::NoFile => Failure::config(
            "no_release_file",
            format!(
                "There is no {shown}. It says what changes are joined to and which commands check them."
            ),
        ),
        NoScenarios::Unreadable(error) => Failure::config(
            "release_file_unreadable",
            format!("{shown} cannot be read: {error}."),
        ),
        NoScenarios::Invalid(error) => Failure::config(
            "invalid_release_file",
            format!("{shown} is not valid: {error}"),
        ),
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
