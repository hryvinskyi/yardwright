//! What `yw init` found, in the form it is printed in as JSON.

use serde::Serialize;
use yw_domain::run::machine_project::FoundProject;
use yw_run_local::Offers;

use super::super::run::Surveyed;
use super::readers::{Reader, Said};

/// All that was found.
#[derive(Serialize)]
pub(super) struct Shown<'a> {
    #[serde(flatten)]
    pub(super) project: FoundProject,
    pub(super) is_repository: bool,
    /// The file of the run settings, or where it would be.
    pub(super) settings: Option<String>,
    /// The extensions that were asked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) extensions: Vec<ShownReader<'a>>,
}

/// An extension that was asked about the project.
#[derive(Serialize)]
pub(super) struct ShownReader<'a> {
    pub(super) id: &'a str,
    pub(super) version: &'a str,
    /// How many components it told of.
    pub(super) components: usize,
    /// How many commands it told of.
    pub(super) commands: usize,
    /// How many of both are about files that are not there, or cannot be shown as they are told.
    pub(super) left_out: usize,
    /// Why it told nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) why: Option<&'a str>,
    /// The beginning of what it printed beside its answer.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub(super) errors: &'a str,
}

impl<'a> Shown<'a> {
    /// What was `surveyed`, with what is offered of it and the `readers` that were asked too; a program is
    /// looked for in the folders of `path`.
    pub(super) fn of(
        surveyed: &Surveyed,
        offers: &Offers<'_>,
        readers: &'a [Reader],
        path: Option<&str>,
    ) -> Self {
        let place = surveyed.place.as_ref();
        let left_out = &surveyed.look.found.not_looked_at.told;
        Self {
            project: surveyed.found(offers, path),
            is_repository: place.is_some(),
            settings: place.map(|place| place.settings.display().to_string()),
            extensions: readers.iter().map(|one| reader(one, left_out)).collect(),
        }
    }
}

fn reader<'a>(reader: &'a Reader, left_out: &[(String, usize)]) -> ShownReader<'a> {
    let (components, commands, why) = match &reader.said {
        Said::Told {
            components,
            commands,
        } => (*components, *commands, None),
        Said::Nothing(why) => (0, 0, Some(why.as_str())),
    };
    let left_out = left_out.iter().find(|(by, _)| *by == reader.id);
    ShownReader {
        id: &reader.id,
        version: &reader.version,
        components,
        commands,
        left_out: left_out.map_or(0, |(_, count)| *count),
        why,
        errors: &reader.errors,
    }
}
