//! What a person wants the commands of a machine to be: as they typed it, and as it holds together.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::CommandsPart;
use super::place::{CommandsFault, CommandsFieldRefused, ListRefused};
use super::rows::{AllowedCommands, NamedCommand, NamedCommands, VariableNames};
use crate::run::copied::{CopiedPaths, CopiedPathsError};

/// A named command as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowDraft {
    /// The row it is made of, by its place in the list that was shown, from 0; `None` for a new one.
    pub was: Option<usize>,
    /// What a person calls it.
    pub name: String,
    /// The command.
    pub command: String,
}

/// A row that is one text, as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextDraft {
    /// The row it is made of, by its place in the list that was shown, from 0; `None` for a new one.
    pub was: Option<usize>,
    /// What it says.
    pub text: String,
}

/// The parts that a person changed, as they typed them; `None` for one that stays as it is. The rows
/// of a part are all it is to have, in their new order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandsDraft {
    /// What makes a tree ready.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepare: Option<Vec<RowDraft>>,
    /// What judges the work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<RowDraft>>,
    /// What runs before the work is pushed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_push: Option<Vec<RowDraft>>,
    /// What cleans up after a tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clean_up: Option<Vec<RowDraft>>,
    /// What an agent may run beside the checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<TextDraft>>,
    /// The environment variables that the commands get.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variables: Option<Vec<TextDraft>>,
    /// The files that every tree gets from the checkout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<Vec<TextDraft>>,
}

/// A row that is wanted: a named command, or a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedRow<T> {
    /// The row it is made of, by its place in the list that was shown; `None` for a new one.
    pub was: Option<usize>,
    /// What it is to be.
    pub is: T,
}

/// What a person wants of the commands. It holds together by itself; whether the rows are there that
/// others are made of is for whoever has the file to say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WantedCommands {
    prepare: Option<Vec<WantedRow<NamedCommand>>>,
    checks: Option<Vec<WantedRow<NamedCommand>>>,
    before_push: Option<Vec<WantedRow<NamedCommand>>>,
    clean_up: Option<Vec<WantedRow<NamedCommand>>>,
    commands: Option<Vec<WantedRow<String>>>,
    variables: Option<Vec<WantedRow<String>>>,
    copy: Option<Vec<WantedRow<String>>>,
}

/// What one part is to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WantedPart<'a> {
    /// These commands.
    Named(&'a [WantedRow<NamedCommand>]),
    /// These texts.
    Texts(&'a [WantedRow<String>]),
}

impl WantedPart<'_> {
    /// For each row that is wanted, the place of the one it is made of; `None` for a new one.
    pub fn made_of(&self) -> Vec<Option<usize>> {
        match self {
            Self::Named(rows) => rows.iter().map(|row| row.was).collect(),
            Self::Texts(rows) => rows.iter().map(|row| row.was).collect(),
        }
    }
}

impl WantedCommands {
    /// The parts that are to change, with what each is to be.
    pub fn parts(&self) -> BTreeMap<CommandsPart, WantedPart<'_>> {
        let named = [
            (CommandsPart::Prepare, &self.prepare),
            (CommandsPart::Checks, &self.checks),
            (CommandsPart::BeforePush, &self.before_push),
            (CommandsPart::CleanUp, &self.clean_up),
        ];
        let named = named
            .into_iter()
            .filter_map(|(part, rows)| Some((part, WantedPart::Named(rows.as_deref()?))));
        let texts = [
            (CommandsPart::Commands, &self.commands),
            (CommandsPart::Variables, &self.variables),
            (CommandsPart::Copy, &self.copy),
        ];
        let texts = texts
            .into_iter()
            .filter_map(|(part, rows)| Some((part, WantedPart::Texts(rows.as_deref()?))));
        named.chain(texts).collect()
    }
}

/// The rows of `part` that say what `is` holds, each made of the one at its place in `was`: no two of
/// the same one.
fn made_of<T>(
    part: CommandsPart,
    was: impl Iterator<Item = Option<usize>>,
    is: impl Iterator<Item = T>,
) -> Result<Vec<WantedRow<T>>, CommandsFieldRefused> {
    let mut taken = BTreeSet::new();
    let rows = was.zip(is).enumerate();
    rows.map(|(at, (was, is))| {
        if was.is_some_and(|was| !taken.insert(was)) {
            return Err(CommandsFieldRefused::was(part, at));
        }
        Ok(WantedRow { was, is })
    })
    .collect()
}

fn named(
    part: CommandsPart,
    rows: &[RowDraft],
) -> Result<Vec<WantedRow<NamedCommand>>, CommandsFieldRefused> {
    let typed = rows.iter();
    let typed = typed.map(|row| (row.name.clone(), row.command.clone()));
    let commands = NamedCommands::parse(typed.collect()).map_err(|why| why.of(part))?;
    let was = rows.iter().map(|row| row.was);
    made_of(part, was, commands.all().iter().cloned())
}

/// The rows of `part`, once `parse` finds that its texts can stand together.
fn texts<T>(
    part: CommandsPart,
    rows: &[TextDraft],
    parse: impl FnOnce(Vec<String>) -> Result<T, ListRefused>,
) -> Result<Vec<WantedRow<String>>, CommandsFieldRefused> {
    let typed = rows.iter().map(|row| row.text.clone());
    parse(typed.clone().collect()).map_err(|why| why.of(part))?;
    made_of(part, rows.iter().map(|row| row.was), typed)
}

/// The paths of the list `rows`, with the place of the row that is none.
fn copied(rows: Vec<String>) -> Result<CopiedPaths, ListRefused> {
    CopiedPaths::parse(rows.clone()).map_err(|refused| {
        let mut same = rows.iter().enumerate();
        let (row, why) = match refused {
            CopiedPathsError::Many => (None, CommandsFault::Many),
            CopiedPathsError::Path { row, why } => (
                same.position(|(_, text)| *text == row),
                CommandsFault::Path(why),
            ),
            CopiedPathsError::Twice(path) => {
                let mut same = same.filter(|(_, text)| *text == path.as_str());
                (same.nth(1).map(|(at, _)| at), CommandsFault::Twice)
            }
        };
        ListRefused {
            row,
            field: None,
            why,
        }
    })
}

impl CommandsDraft {
    /// What it describes.
    ///
    /// # Errors
    /// [`CommandsFieldRefused`] for the first thing that cannot be so on any machine.
    pub fn parse(&self) -> Result<WantedCommands, CommandsFieldRefused> {
        use CommandsPart::{BeforePush, Checks, CleanUp, Commands, Copy, Prepare, Variables};
        let rows = |part, rows: &Option<Vec<RowDraft>>| {
            let rows = rows.as_deref();
            rows.map(|rows| named(part, rows)).transpose()
        };
        let checks = rows(Checks, &self.checks)?;
        if checks.as_ref().is_some_and(Vec::is_empty) {
            return Err(ListRefused::whole(CommandsFault::NoneLeft).of(Checks));
        }
        let commands = self.commands.as_deref();
        let commands = commands.map(|rows| texts(Commands, rows, AllowedCommands::parse));
        let variables = self.variables.as_deref();
        let variables = variables.map(|rows| texts(Variables, rows, VariableNames::parse));
        let copy = self.copy.as_deref();
        let copy = copy.map(|rows| texts(Copy, rows, copied));
        Ok(WantedCommands {
            prepare: rows(Prepare, &self.prepare)?,
            checks,
            before_push: rows(BeforePush, &self.before_push)?,
            clean_up: rows(CleanUp, &self.clean_up)?,
            commands: commands.transpose()?,
            variables: variables.transpose()?,
            copy: copy.transpose()?,
        })
    }
}
