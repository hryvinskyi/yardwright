//! The rows that a browser shows and changes. What a file says beyond their bounds is not shown.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::place::{CommandsFault, ListRefused, RowField};

/// Whether `text` says something, is no longer than it may be, and has only characters that can stand
/// in it.
fn keeps_to(text: &str, is_long: bool, stands: impl Fn(char) -> bool) -> Result<(), CommandsFault> {
    if text.trim().is_empty() {
        Err(CommandsFault::Empty)
    } else if is_long {
        Err(CommandsFault::Long)
    } else if text.chars().all(stands) {
        Ok(())
    } else {
        Err(CommandsFault::Character)
    }
}

/// The `rows`, when there are `most` of them at most, each keeps the `rule`, and no two are the same.
fn distinct(
    rows: Vec<String>,
    most: usize,
    rule: impl Fn(&str) -> Result<(), CommandsFault>,
) -> Result<Vec<String>, ListRefused> {
    if rows.len() > most {
        return Err(ListRefused::whole(CommandsFault::Many));
    }
    let mut before = BTreeSet::new();
    for (at, row) in rows.iter().enumerate() {
        rule(row).map_err(|why| ListRefused::row(at, why))?;
        if !before.insert(row) {
            return Err(ListRefused::row(at, CommandsFault::Twice));
        }
    }
    Ok(rows)
}

/// A command with the name a person gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NamedCommand {
    name: String,
    command: String,
}

impl NamedCommand {
    /// The longest name, in characters.
    pub const MAX_NAME_CHARS: usize = 60;

    /// The longest command, in bytes.
    pub const MAX_COMMAND_BYTES: usize = 1000;

    fn parse(name: String, command: String) -> Result<Self, (RowField, CommandsFault)> {
        let is_long = name.chars().count() > Self::MAX_NAME_CHARS;
        keeps_to(&name, is_long, |c| !c.is_control()).map_err(|why| (RowField::Name, why))?;
        let is_long = command.len() > Self::MAX_COMMAND_BYTES;
        keeps_to(&command, is_long, |c| c == '\n' || !c.is_control())
            .map_err(|why| (RowField::Command, why))?;
        Ok(Self { name, command })
    }

    /// What a person calls it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The command, which can have several lines.
    pub fn command(&self) -> &str {
        &self.command
    }
}

/// A named command as it travels.
#[derive(Deserialize)]
struct NamedFields {
    name: String,
    command: String,
}

/// Commands in the order they run, each of another name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<NamedFields>")]
pub struct NamedCommands(Vec<NamedCommand>);

impl NamedCommands {
    /// The most commands of a list.
    pub const MAX: usize = 20;

    /// The commands of these names, each a name and what it runs.
    ///
    /// # Errors
    /// [`ListRefused`] for the first rule that a row breaks.
    pub fn parse(rows: Vec<(String, String)>) -> Result<Self, ListRefused> {
        if rows.len() > Self::MAX {
            return Err(ListRefused::whole(CommandsFault::Many));
        }
        let mut named = BTreeSet::new();
        let mut commands = Vec::with_capacity(rows.len());
        for (at, (name, command)) in rows.into_iter().enumerate() {
            let command = NamedCommand::parse(name, command)
                .map_err(|(field, why)| ListRefused::field(at, field, why))?;
            if !named.insert(command.name.clone()) {
                let name = RowField::Name;
                return Err(ListRefused::field(at, name, CommandsFault::Twice));
            }
            commands.push(command);
        }
        Ok(Self(commands))
    }

    /// The commands.
    pub fn all(&self) -> &[NamedCommand] {
        &self.0
    }
}

impl TryFrom<Vec<NamedFields>> for NamedCommands {
    type Error = ListRefused;

    fn try_from(rows: Vec<NamedFields>) -> Result<Self, Self::Error> {
        Self::parse(
            rows.into_iter()
                .map(|row| (row.name, row.command))
                .collect(),
        )
    }
}

/// The commands that an agent may run beside those of the checks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>")]
pub struct AllowedCommands(Vec<String>);

impl AllowedCommands {
    /// The most commands.
    pub const MAX: usize = 50;

    /// The longest command, in bytes.
    pub const MAX_BYTES: usize = 200;

    /// Parses a list.
    ///
    /// # Errors
    /// [`ListRefused`] for the first rule that a row breaks.
    pub fn parse(rows: Vec<String>) -> Result<Self, ListRefused> {
        let rule = |command: &str| {
            let is_long = command.len() > Self::MAX_BYTES;
            keeps_to(command, is_long, |c| !c.is_control())
        };
        distinct(rows, Self::MAX, rule).map(Self)
    }

    /// The commands.
    pub fn all(&self) -> &[String] {
        &self.0
    }
}

impl TryFrom<Vec<String>> for AllowedCommands {
    type Error = ListRefused;

    fn try_from(rows: Vec<String>) -> Result<Self, Self::Error> {
        Self::parse(rows)
    }
}

/// The names of the environment variables that the commands get beside those every run passes on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>")]
pub struct VariableNames(Vec<String>);

impl VariableNames {
    /// The most names.
    pub const MAX: usize = 50;

    /// The longest name, in bytes.
    pub const MAX_BYTES: usize = 100;

    /// Parses a list.
    ///
    /// # Errors
    /// [`ListRefused`] for the first rule that a row breaks.
    pub fn parse(rows: Vec<String>) -> Result<Self, ListRefused> {
        let rule = |name: &str| {
            let is_long = name.len() > Self::MAX_BYTES;
            keeps_to(name, is_long, |c| c.is_ascii_alphanumeric() || c == '_')?;
            if name.starts_with(|c: char| c.is_ascii_digit()) {
                return Err(CommandsFault::Character);
            }
            Ok(())
        };
        distinct(rows, Self::MAX, rule).map(Self)
    }

    /// The names.
    pub fn all(&self) -> &[String] {
        &self.0
    }
}

impl TryFrom<Vec<String>> for VariableNames {
    type Error = ListRefused;

    fn try_from(rows: Vec<String>) -> Result<Self, Self::Error> {
        Self::parse(rows)
    }
}
