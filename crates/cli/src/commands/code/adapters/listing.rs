//! The programs that the settings allow, as a person and a program read them.

use std::path::Path;

use serde::Serialize;
use yw_secret::model::shown;

use super::host;
use super::settings::{Entry, Kind};

/// The programs of a machine for a repository.
#[derive(Debug, Serialize)]
pub(super) struct Listing {
    /// The settings that name them.
    settings: String,
    adapters: Vec<Listed>,
}

/// One program.
#[derive(Debug, Serialize)]
pub(super) struct Listed {
    id: String,
    version: String,
    program: String,
    sha256: String,
    speaks: &'static str,
    languages: Vec<String>,
    operations: Vec<&'static str>,
    preferred: bool,
    /// Whether the entry gives it settings of its own to begin with.
    has_initialization: bool,
    /// Why it cannot be started, and what to do.
    #[serde(skip_serializing_if = "Option::is_none")]
    refused: Option<String>,
}

impl Listing {
    /// Looks at each program without starting it.
    pub(super) fn of(settings: &Path, entries: &[Entry]) -> Self {
        Self {
            settings: settings.display().to_string(),
            adapters: entries.iter().map(Listed::of).collect(),
        }
    }

    pub(super) fn told(&self) -> String {
        let settings = shown(&self.settings);
        if self.adapters.is_empty() {
            return format!(
                "No program outside is allowed to answer questions of this code.\n\
                 yw code adapters allow writes one into {settings}"
            );
        }
        let all: Vec<_> = self.adapters.iter().map(Listed::told).collect();
        format!("Allowed by {settings}\n\n{}", all.join("\n\n"))
    }
}

impl Listed {
    pub(super) fn of(entry: &Entry) -> Self {
        let program = entry.as_program();
        Self {
            id: entry.id().to_string(),
            version: program.program.version().to_owned(),
            program: entry.file.display().to_string(),
            sha256: entry.digest.to_string(),
            speaks: match entry.kind {
                Kind::Facts => "the contract of yw",
                Kind::LanguageServer => "the language server protocol",
            },
            languages: program.languages.iter().map(ToString::to_string).collect(),
            operations: program.operations.iter().map(|one| one.name()).collect(),
            preferred: program.preferred,
            has_initialization: entry.initialization.is_some(),
            refused: host::can_start(entry).err(),
        }
    }

    pub(super) fn told(&self) -> String {
        let state = self.refused.as_deref().map(shown);
        let state = state.map_or_else(
            || "can be started".to_owned(),
            |why| format!("cannot be started: {why}"),
        );
        let preferred = if self.preferred { "  preferred" } else { "" };
        let settings = if self.has_initialization {
            "\n  begins with the settings of its entry"
        } else {
            ""
        };
        format!(
            "{} {}  {}{preferred}\n  {}\n  {} for {}{settings}\n  {state}",
            self.id,
            shown(&self.version),
            self.speaks,
            shown(&self.program),
            self.operations.join(", "),
            self.languages.join(", ")
        )
    }
}
