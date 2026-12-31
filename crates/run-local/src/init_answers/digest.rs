//! What tells whether a project still proposes what a person was shown.

use std::fmt::Display;

use serde::Serialize;
use yw_domain::run::commands::CommandsPart;
use yw_domain::run::machine_project::ProjectDigest;
use yw_settings_text::sha256_of;

use super::kept::Answer;
use super::{Offer, Offers};
use crate::commands_file::CommandsFile;
use crate::settings::SettingsError;

/// All that decides what is written for a person who says something of the proposals.
#[derive(Serialize)]
struct Shown<'a> {
    base: Option<&'a str>,
    proposals: Vec<Proposed<'a>>,
    settings: Option<&'a str>,
    answers: &'a [Answer],
}

#[derive(Serialize)]
struct Proposed<'a> {
    id: &'a str,
    part: CommandsPart,
    row: &'a str,
    commands: Vec<&'a str>,
    /// What the scripts behind it do, each with how much of it is not shown.
    runs: Vec<(&'a str, usize)>,
    is_marked: bool,
}

impl<'a> Proposed<'a> {
    fn of(offer: &'a Offer) -> Self {
        let proposal = &offer.proposal;
        let runs = proposal.runs.iter();
        Self {
            id: &proposal.id,
            part: offer.part,
            row: &offer.row,
            commands: proposal.commands.iter().map(|one| &*one.text).collect(),
            runs: runs.map(|runs| (&*runs.text, runs.more)).collect(),
            is_marked: offer.is_marked,
        }
    }
}

impl Offers<'_> {
    /// What tells whether all this is still so, with the `base` that new settings would begin with.
    ///
    /// # Errors
    /// The failure to write it down.
    pub fn digest(&self, base: Option<&str>) -> Result<ProjectDigest, SettingsError> {
        let shown = Shown {
            base,
            proposals: self.all.iter().map(Proposed::of).collect(),
            settings: self.file.map(CommandsFile::text),
            answers: &self.answers.0,
        };
        let form = |error: &dyn Display| SettingsError::Form(error.to_string());
        let digest = sha256_of(&shown).map_err(|error| form(&error))?;
        ProjectDigest::parse(&digest).map_err(|error| form(&error))
    }
}
