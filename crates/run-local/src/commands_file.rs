//! What the browser reads and changes of what runs execute: the commands, the variables and the copied
//! files, as the file of the run settings says them. Texts come in and go out here; nothing reads or
//! writes a file.

mod editing;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use serde::Serialize;

use yw_domain::run::commands::{
    AllowedCommands, CommandsDigest, CommandsFieldRefused, CommandsPart, ListRefused,
    MachineCommands, NamedCommands, StandingPart, VariableNames, WantedCommands, WantedPart,
};
use yw_domain::run::copied::CopiedPath;
use yw_settings_text::{edited, has_windows_ends, sha256_of};

use crate::run_text::{ChangeRefused, Changed, Tables};
use crate::settings::{CheckCommand, FileText, ProjectCheck, RunFile, RunSettings, SettingsError};

/// The commands of a machine with the text they stand in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandsFile {
    text: FileText,
    said: BTreeMap<CommandsPart, Said>,
    /// The parts whose key is in the text, whether it says anything or not.
    keys: BTreeSet<CommandsPart>,
    standing: MachineCommands,
    digest: CommandsDigest,
}

/// What the file says of a part, also beyond the bounds of the form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
enum Said {
    Named(Vec<ProjectCheck>),
    Texts(Vec<String>),
}

impl Said {
    /// What `settings` say of `part`.
    fn of(settings: &RunSettings, part: CommandsPart) -> Self {
        match part {
            CommandsPart::Prepare => Self::commands(&settings.prepare),
            CommandsPart::Checks => Self::Named(settings.checks.clone()),
            CommandsPart::BeforePush => Self::commands(&settings.before_push),
            CommandsPart::CleanUp => Self::commands(&settings.clean_up),
            CommandsPart::Commands => Self::Texts(settings.commands.clone()),
            CommandsPart::Variables => Self::Texts(settings.variables.clone()),
            CommandsPart::Copy => {
                let paths = settings.copy.iter().map(CopiedPath::as_str);
                Self::Texts(paths.map(str::to_owned).collect())
            }
        }
    }

    fn commands(rows: &[CheckCommand]) -> Self {
        Self::Named(rows.iter().cloned().map(ProjectCheck::Command).collect())
    }

    /// How many rows there are.
    const fn len(&self) -> usize {
        match self {
            Self::Named(rows) => rows.len(),
            Self::Texts(rows) => rows.len(),
        }
    }

    /// Whether it is just what is `wanted`.
    fn is(&self, wanted: &WantedPart<'_>) -> bool {
        match (self, wanted) {
            (Self::Named(rows), WantedPart::Named(wanted)) => {
                let rows = rows.iter().map(ProjectCheck::command);
                // No form says where a command runs.
                let rows = rows.map(|row| row.filter(|row| row.on.is_none()));
                let rows = rows.map(|row| row.map(|row| (row.name.as_str(), &*row.command)));
                rows.eq(wanted
                    .iter()
                    .map(|row| Some((row.is.name(), row.is.command()))))
            }
            (Self::Texts(rows), WantedPart::Texts(wanted)) => {
                rows.iter().eq(wanted.iter().map(|row| &row.is))
            }
            (Self::Named(_), WantedPart::Texts(_)) | (Self::Texts(_), WantedPart::Named(_)) => {
                false
            }
        }
    }
}

/// What `settings` say of every part.
fn said(settings: &RunSettings) -> BTreeMap<CommandsPart, Said> {
    let parts = CommandsPart::ALL.into_iter();
    parts.map(|part| (part, Said::of(settings, part))).collect()
}

/// What `settings` say, as far as the form shows it.
fn standing(settings: &RunSettings) -> MachineCommands {
    fn part<T>(rows: Result<T, ListRefused>) -> StandingPart<T> {
        rows.map_or(StandingPart::InFile, StandingPart::Rows)
    }
    let named = |rows: Vec<&CheckCommand>| {
        // The form has no field for where a command runs.
        if rows.iter().any(|row| row.on.is_some()) {
            return StandingPart::InFile;
        }
        let rows = rows
            .iter()
            .map(|row| (row.name.clone(), row.command.clone()));
        part(NamedCommands::parse(rows.collect()))
    };
    MachineCommands {
        prepare: named(settings.prepare.iter().collect()),
        // The form has no fields for a check that is made by a program which is plugged in.
        checks: match settings.checks.iter().map(ProjectCheck::command).collect() {
            Some(commands) => named(commands),
            None => StandingPart::InFile,
        },
        before_push: named(settings.before_push.iter().collect()),
        clean_up: named(settings.clean_up.iter().collect()),
        commands: part(AllowedCommands::parse(settings.commands.clone())),
        variables: part(VariableNames::parse(settings.variables.clone())),
        copy: StandingPart::Rows(settings.copy.clone()),
    }
}

impl CommandsFile {
    /// The commands by the `text` of the run settings.
    ///
    /// # Errors
    /// [`SettingsError`] when no run could follow the text.
    pub fn read(text: String) -> Result<Self, SettingsError> {
        let form = |error: &dyn Display| SettingsError::Form(error.to_string());
        let settings = RunFile::parse(&text)?.settings;
        let said = said(&settings);
        let run = Tables::of(&text).ok_or(SettingsError::NoChecks)?.run;
        let parts = CommandsPart::ALL.into_iter();
        let digest = sha256_of(&said).map_err(|error| form(&error))?;
        Ok(Self {
            keys: parts
                .filter(|part| run.contains_key(part.as_str()))
                .collect(),
            standing: standing(&settings),
            digest: CommandsDigest::parse(&digest).map_err(|error| form(&error))?,
            text: text.into(),
            said,
        })
    }

    /// The text of the run settings.
    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    /// What tells whether the commands are still these.
    pub const fn digest(&self) -> &CommandsDigest {
        &self.digest
    }

    /// What each part says.
    pub const fn standing(&self) -> &MachineCommands {
        &self.standing
    }

    /// The rows of a `part` that has names, each with its command; one that a program judges has none.
    pub(crate) fn named(&self, part: CommandsPart) -> impl Iterator<Item = (&str, Option<&str>)> {
        let rows = match self.said.get(&part) {
            Some(Said::Named(rows)) => &**rows,
            Some(Said::Texts(_)) | None => &[],
        };
        rows.iter().map(|row| {
            let command = row.command().map(|check| &*check.command);
            (row.name(), command)
        })
    }

    /// This file with the parts made what is `wanted`, asked for by a person who was shown the commands
    /// that `seen` tells.
    ///
    /// # Errors
    /// [`ChangeRefused`] when they were changed since, when a part cannot be so, and when the text cannot
    /// be changed alone.
    pub fn changed(
        &self,
        seen: &CommandsDigest,
        wanted: &WantedCommands,
    ) -> Result<Self, ChangeRefused<CommandsFieldRefused>> {
        if *seen != self.digest {
            return Err(ChangeRefused::Changed);
        }
        let mut parts = wanted.parts();
        for (part, wanted) in &parts {
            self.can_be(*part, wanted)?;
        }
        parts.retain(|part, wanted| !self.says(*part, wanted));
        let ends_as_on_windows = has_windows_ends(self.text());
        let text = edited(self.text(), |document| {
            editing::edit(document, &parts, ends_as_on_windows)
        })
        .map_err(ChangeRefused::of_text)?;
        let next = Self::read(text).map_err(|_| ChangeRefused::Unsafe)?;
        let is_whole = self.is_changed_alone(&next, wanted);
        is_whole.then_some(next).ok_or(ChangeRefused::Unsafe)
    }

    /// The parts whose key is in the text, whether it says anything or not.
    pub const fn keys(&self) -> &BTreeSet<CommandsPart> {
        &self.keys
    }

    /// The parts that say something else in `other`.
    pub fn differs_in(&self, other: &Self) -> BTreeSet<CommandsPart> {
        self.says_otherwise_than(&other.said)
    }

    /// The parts that say something else here than a run `began_with`; every part when that is not
    /// known.
    pub fn differs_from(&self, began_with: Option<&RunSettings>) -> BTreeSet<CommandsPart> {
        began_with.map_or_else(
            || CommandsPart::ALL.into(),
            |settings| self.says_otherwise_than(&said(settings)),
        )
    }

    fn says_otherwise_than(&self, said: &BTreeMap<CommandsPart, Said>) -> BTreeSet<CommandsPart> {
        let parts = CommandsPart::ALL.into_iter();
        parts
            .filter(|part| self.said.get(part) != said.get(part))
            .collect()
    }

    /// The parts whose key is in `other` and not in this one.
    pub fn lacks_keys_of(&self, other: &Self) -> BTreeSet<CommandsPart> {
        other.keys.difference(&self.keys).copied().collect()
    }

    fn says(&self, part: CommandsPart, wanted: &WantedPart<'_>) -> bool {
        self.said.get(&part).is_some_and(|said| said.is(wanted))
    }

    /// Whether the form changes `part`, and every row is there that one of the `wanted` is made of.
    fn can_be(
        &self,
        part: CommandsPart,
        wanted: &WantedPart<'_>,
    ) -> Result<(), CommandsFieldRefused> {
        if self.standing.is_in_file(part) {
            return Err(CommandsFieldRefused::in_file(part));
        }
        let there = self.said.get(&part).map_or(0, Said::len);
        let made_of = wanted.made_of();
        match made_of
            .iter()
            .position(|was| was.is_some_and(|was| was >= there))
        {
            Some(row) => Err(CommandsFieldRefused::was(part, row)),
            None => Ok(()),
        }
    }

    /// Whether `next` says what is `wanted`, and beside it just what this one says.
    fn is_changed_alone(&self, next: &Self, wanted: &WantedCommands) -> bool {
        let parts = wanted.parts();
        let keys: Vec<&str> = parts.keys().map(|part| part.as_str()).collect();
        let changed = Changed {
            keys: &keys,
            within: &[],
        };
        let rest = |file: &Self| Tables::of(file.text()).map(|tables| tables.without(&changed));
        parts.iter().all(|(part, wanted)| next.says(*part, wanted))
            && rest(self).is_some_and(|before| rest(next) == Some(before))
    }
}
