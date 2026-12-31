//! The file of the repository that says how changes are joined, checked and published.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::PathBuf;

use yw_candidate::ScenarioError;
use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_run_local::{CandidateFault, ReleaseError, ReleaseFile, ReleaseScenario};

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

impl NoScenarios {
    /// Why, for whoever is not at this machine; none where there is no file.
    pub(super) fn elsewhere(&self) -> Option<String> {
        match self {
            Self::NoFile => None,
            Self::Unreadable(error) => {
                Some(format!("{} cannot be read: {error}", ReleaseFile::NAME))
            }
            Self::Invalid(error) => Some(invalid(error)),
        }
    }

    /// Why nothing can be done by the file in the repository of `dirs`.
    pub(super) fn failure(&self, dirs: &GitDirs) -> Failure {
        let path = place(dirs);
        let shown = path.display();
        match self {
            Self::NoFile => Failure::config(
                "no_release_file",
                format!(
                    "There is no {shown}. It says what changes are joined to and which commands check them."
                ),
            ),
            Self::Unreadable(error) => Failure::config(
                "release_file_unreadable",
                format!("{shown} cannot be read: {error}."),
            ),
            Self::Invalid(error) => Failure::config(
                "invalid_release_file",
                format!("{shown} is not valid: {error}"),
            )
            .telling(invalid(error)),
        }
    }
}

/// What is said of a file that breaks a rule. A command can stand in any place of it by mistake, and the value
/// of a variable where its name belongs: a fault that quotes what is no name is told without its words.
fn invalid(error: &ReleaseError) -> String {
    let line = match error {
        ReleaseError::Form { line, .. } => *line,
        ReleaseError::Name(_)
        | ReleaseError::Candidate {
            fault:
                CandidateFault::Base(..)
                | CandidateFault::Recipient(_)
                | CandidateFault::Time { .. }
                | CandidateFault::Variable { .. }
                | CandidateFault::Files { .. },
            ..
        } => None,
        ReleaseError::NoCandidates
        | ReleaseError::SameName(_)
        | ReleaseError::Candidate {
            fault:
                CandidateFault::WhichBase
                | CandidateFault::NoTrials
                | CandidateFault::EmptyCommand
                | CandidateFault::Extension(_)
                | CandidateFault::Words { .. }
                | CandidateFault::NoFiles
                | CandidateFault::TooMuchByHand
                | CandidateFault::Scenario(ScenarioError::NoChecks | ScenarioError::Twice(_)),
            ..
        } => return format!("{} is not valid: {error}", ReleaseFile::NAME),
    };
    let place = line.map_or_else(String::new, |line| format!("Line {line} of "));
    format!(
        "{place}{} is not as yw expects it. yw candidate show says more in the terminal.",
        ReleaseFile::NAME
    )
}

/// What the file of the repository says of the candidate called `name`.
pub(super) fn scenario_called(name: &str, dirs: &GitDirs) -> Result<ReleaseScenario, Failure> {
    let file = read(dirs).map_err(|none| none.failure(dirs))?;
    named(&file, name, dirs)
}

/// What the `file` in the repository of `dirs` says of the candidate called `name`.
pub(super) fn named(
    file: &ReleaseFile,
    name: &str,
    dirs: &GitDirs,
) -> Result<ReleaseScenario, Failure> {
    file.named(name).cloned().ok_or_else(|| {
        let names: Vec<&str> = file.names().collect();
        Failure::config(
            "no_such_candidate",
            format!(
                "{} has no candidate {name}. It has: {}.",
                place(dirs).display(),
                names.join(", ")
            ),
        )
    })
}
