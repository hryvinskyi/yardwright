//! What the release that is being built brings, from `CHANGELOG.md`.

use std::fs;
use std::io;
use std::path::Path;

use thiserror::Error;

/// The file, relative to the repository's root.
pub const FILE: &str = "CHANGELOG.md";

/// The version of the workspace.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Why there are no notes.
#[derive(Debug, Error)]
pub enum NotesError {
    /// The file could not be read.
    #[error("{FILE}: {0}")]
    Unread(#[source] io::Error),
    /// The file says nothing of the version.
    #[error("{FILE} says nothing under \"## {VERSION} (<date>)\"")]
    NoEntry,
}

/// The notes of the workspace's version.
///
/// # Errors
/// [`NotesError`] when the file cannot be read or says nothing of that version.
pub fn of_this_version(root: &Path) -> Result<String, NotesError> {
    let changelog = fs::read_to_string(root.join(FILE)).map_err(NotesError::Unread)?;
    let notes = notes(&changelog, VERSION).ok_or(NotesError::NoEntry)?;
    Ok(notes.to_owned())
}

/// What stands under the heading of `version`, up to the next release.
fn notes<'a>(changelog: &'a str, version: &str) -> Option<&'a str> {
    let entries = changelog.split("\n## ").skip(1);
    let mut told = entries.filter_map(|entry| entry.split_once('\n'));
    let (_, notes) = told.find(|(heading, _)| {
        let dated = heading.strip_prefix(version);
        dated.is_some_and(|date| date.starts_with(" (") && date.ends_with(')'))
    })?;
    let notes = notes.trim();
    (!notes.is_empty()).then_some(notes)
}

#[cfg(test)]
mod tests {
    use super::notes;

    #[test]
    fn a_release_has_notes_only_under_a_heading_of_its_own_with_a_date() {
        let changelog = "# Changes\n\n## Unreleased\n\n- Three\n\n## 0.10.0 (2026-03-03)\n\n\
                         ### New\n\n- Two\n\n## 0.1.1\n\n- Undated\n\n## 0.1.0 (2026-03-01)\n\n- One\n\n\
                         ## 0.0.9 (2026-02-01)\n\n";
        assert_eq!(notes(changelog, "0.10.0"), Some("### New\n\n- Two"));
        assert_eq!(notes(changelog, "0.1.0"), Some("- One"));
        for missing in ["0.1.1", "0.0.9", "0.10", "0.2.0"] {
            assert_eq!(notes(changelog, missing), None, "{missing}");
        }
    }
}
