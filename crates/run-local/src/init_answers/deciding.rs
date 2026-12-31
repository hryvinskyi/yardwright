//! What a person makes of the proposals: the settings as they are to be, and the answers to keep.

use std::collections::BTreeSet;

use thiserror::Error;

use yw_domain::run::commands::{
    CommandsDraft, CommandsFieldRefused, CommandsPart, CommandsPlace, RowDraft, WantedCommands,
};
use yw_domain::run::machine_project::{OwnCheck, ProjectDraft, ProposalChoice};
use yw_settings_text::value_of;

use super::kept::{Answer, Answers, Taken};
use super::{Offer, Offers, Stands, says};
use crate::commands_file::CommandsFile;
use crate::run_text::ChangeRefused;
use crate::settings::SettingsError;

const HEAD: &str = "\
# What yw runs for this checkout, on this machine alone. `yw init` wrote it, and it is yours to change.
";

/// What stands in new settings in place of the branch that nobody could name.
const NO_BASE: &str = "\
# The branch that runs begin from, as \"<remote>/<branch>\", or \"<branch>\" in a repository without a remote:
# base = \"\"
";

/// A row that the settings get, or that runs something else in them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub part: CommandsPart,
    pub name: String,
    pub was: Option<String>,
    pub command: String,
}

/// The `lines` as a person can write them into the settings.
pub fn as_rows(lines: &[Line]) -> String {
    let rows = lines.iter().map(|line| {
        let says = |text: &str| value_of(text, false).map(|text| text.to_string());
        let [name, command] =
            [&line.name, &line.command].map(|text| says(text).unwrap_or_default());
        let part = line.part.as_str();
        format!("\n[[run.{part}]]\nname = {name}\ncommand = {command}\n")
    });
    rows.collect()
}

/// What is to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decided {
    pub lines: Vec<Line>,
    /// The run settings; `None` when they stay as they are.
    pub settings: Option<CommandsFile>,
    /// `None` when nothing was decided.
    pub answers: Option<Answers>,
}

/// Why nothing can be made of what a person says.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ChoiceRefused {
    #[error("the look proposed nothing that is called '{0}'")]
    Unknown(String),
    /// The project does not decide between these commands.
    #[error("the project does not say which command '{id}' is")]
    Open { id: String, commands: Vec<String> },
    #[error("'{id}' is in the settings, as '{row}'")]
    IsThere { id: String, row: String },
    #[error("another check is called '{0}'")]
    NameTaken(String),
    #[error("a run needs one check at least")]
    NoCheck,
    /// A part of the settings, or a row of it, cannot be as it was wanted.
    #[error("{}: {refused}", place_of(refused, row.as_deref()))]
    Field {
        /// The name of the row; none when it is the part as a whole.
        row: Option<String>,
        refused: CommandsFieldRefused,
    },
    /// The person can write the lines into the settings on their own.
    #[error("{why}")]
    ByHand {
        why: ChangeRefused<CommandsFieldRefused>,
        lines: Vec<Line>,
    },
    #[error(transparent)]
    Settings(#[from] SettingsError),
}

fn place_of(refused: &CommandsFieldRefused, row: Option<&str>) -> String {
    let part = refused.place.part.as_str();
    row.map_or_else(|| part.to_owned(), |row| format!("{part}, {row}"))
}

impl Offer {
    /// The command that its row runs.
    fn stands_with(&self) -> Option<&String> {
        match &self.stands {
            Stands::New | Stands::LeftOut => None,
            Stands::There { command } | Stands::Changed { command } | Stands::Yours { command } => {
                Some(command)
            }
        }
    }

    /// What the settings get when it is taken with `command`; `None` when they have that.
    pub fn line(&self, command: &str) -> Option<Line> {
        let was = self.stands_with();
        (was.map(String::as_str) != Some(command)).then(|| Line {
            part: self.part,
            name: self.row.clone(),
            was: was.cloned(),
            command: command.to_owned(),
        })
    }

    /// The only command that the project names for it.
    fn only_command(&self) -> Result<&str, ChoiceRefused> {
        match &*self.proposal.commands {
            [command] => Ok(&command.text),
            commands => Err(ChoiceRefused::Open {
                id: self.proposal.id.clone(),
                commands: commands.iter().map(|one| one.text.clone()).collect(),
            }),
        }
    }

    /// What its row is to run, and whether the person says so; `None` when it is to have none.
    fn chosen<'a>(
        &'a self,
        choice: Option<&'a ProposalChoice>,
    ) -> Result<Option<(&'a str, bool)>, ChoiceRefused> {
        let stands = self.stands_with().map(String::as_str);
        match (choice, &self.stands) {
            (Some(ProposalChoice::Set(command)), _) => Ok(Some((command, true))),
            (Some(ProposalChoice::Take), Stands::There { command }) => Ok(Some((
                command,
                self.is_own && !says(&self.proposal, command),
            ))),
            (Some(ProposalChoice::Leave), Stands::There { .. }) => Err(ChoiceRefused::IsThere {
                id: self.proposal.id.clone(),
                row: self.row.clone(),
            }),
            (Some(ProposalChoice::Take), _) => Ok(Some((self.only_command()?, false))),
            (None, _) if self.is_marked => Ok(Some((self.only_command()?, false))),
            // Whoever leaves a change of the project aside keeps the command as their own.
            (Some(ProposalChoice::Leave), Stands::Changed { command }) => Ok(Some((command, true))),
            (Some(ProposalChoice::Leave) | None, _) => {
                Ok(stands.map(|command| (command, self.is_own)))
            }
        }
    }
}

impl Offers<'_> {
    /// What a person says in the `draft` comes to. New settings begin with the `base`, if there is one.
    ///
    /// # Errors
    /// [`ChoiceRefused`] for the first choice that cannot be followed, and when the settings cannot be so.
    pub fn decide(
        &self,
        draft: &ProjectDraft,
        base: Option<&str>,
    ) -> Result<Decided, ChoiceRefused> {
        let ids: BTreeSet<&String> = self.all.iter().map(|offer| &offer.proposal.id).collect();
        if let Some(id) = draft.proposals.keys().find(|id| !ids.contains(id)) {
            return Err(ChoiceRefused::Unknown(id.clone()));
        }
        let mut lines = Vec::new();
        let mut answers = Vec::new();
        for offer in &self.all {
            let choice = draft.proposals.get(&offer.proposal.id);
            let chosen = offer.chosen(choice)?;
            lines.extend(chosen.and_then(|(command, _)| offer.line(command)));
            let taken = chosen.map(|(command, is_own)| Taken {
                row: offer.row.clone(),
                command: command.to_owned(),
                is_own,
            });
            answers.push(Answer::new(&offer.proposal, taken));
        }
        self.add_checks(&draft.checks, &mut lines)?;
        answers.extend(self.unasked.iter().copied().cloned());
        let answers = Answers(answers);
        let settings = match self.file {
            None => Some(new_settings(&lines, base)?),
            Some(_) if lines.is_empty() => None,
            Some(file) => Some(changed(file, &lines)?),
        };
        let is_decided =
            settings.is_some() || !draft.proposals.is_empty() && answers != *self.answers;
        Ok(Decided {
            lines,
            settings,
            answers: is_decided.then_some(answers),
        })
    }

    /// Adds the person's own `checks` that are not in the settings to the `lines`.
    fn add_checks(&self, checks: &[OwnCheck], lines: &mut Vec<Line>) -> Result<(), ChoiceRefused> {
        let part = CommandsPart::Checks;
        for OwnCheck { name, command } in checks {
            let there = self.file.and_then(|file| {
                let mut rows = file.named(part);
                rows.find(|(row, _)| row == name)
            });
            let is_said = |line: &Line| line.part == part && line.name == *name;
            match there {
                Some((_, Some(says))) if says == command && !lines.iter().any(is_said) => {}
                None if !lines.iter().any(is_said) => lines.push(Line {
                    part,
                    name: name.clone(),
                    was: None,
                    command: command.clone(),
                }),
                Some(_) | None => return Err(ChoiceRefused::NameTaken(name.clone())),
            }
        }
        Ok(())
    }
}

/// The part of a `draft` that has rows of a name and a command.
fn rows_of(draft: &mut CommandsDraft, part: CommandsPart) -> Option<&mut Option<Vec<RowDraft>>> {
    match part {
        CommandsPart::Prepare => Some(&mut draft.prepare),
        CommandsPart::Checks => Some(&mut draft.checks),
        CommandsPart::BeforePush => Some(&mut draft.before_push),
        CommandsPart::CleanUp => Some(&mut draft.clean_up),
        CommandsPart::Commands | CommandsPart::Variables | CommandsPart::Copy => None,
    }
}

/// What the form of commands would be told to have the `lines` in the settings beside the rows that
/// `stand` there.
fn drafted(lines: &[Line], stand: impl Fn(CommandsPart) -> Vec<RowDraft>) -> CommandsDraft {
    let mut draft = CommandsDraft::default();
    for line in lines {
        let Some(rows) = rows_of(&mut draft, line.part) else {
            continue;
        };
        let rows = rows.get_or_insert_with(|| stand(line.part));
        match rows.iter_mut().find(|row| row.name == line.name) {
            Some(row) => row.command.clone_from(&line.command),
            None => rows.push(RowDraft {
                was: None,
                name: line.name.clone(),
                command: line.command.clone(),
            }),
        }
    }
    draft
}

/// What the `draft` asks for.
fn wanted(mut draft: CommandsDraft) -> Result<WantedCommands, ChoiceRefused> {
    draft.parse().map_err(|refused| {
        let CommandsPlace {
            part,
            row,
            field: _,
        } = refused.place;
        let rows = rows_of(&mut draft, part).and_then(Option::take);
        let row = row.and_then(|row| rows.unwrap_or_default().into_iter().nth(row));
        ChoiceRefused::Field {
            row: row.map(|row| row.name),
            refused,
        }
    })
}

/// Settings that hold just the `lines`.
fn new_settings(lines: &[Line], base: Option<&str>) -> Result<CommandsFile, ChoiceRefused> {
    if !lines.iter().any(|line| line.part == CommandsPart::Checks) {
        return Err(ChoiceRefused::NoCheck);
    }
    // What the form of commands refuses it could not change later either.
    wanted(drafted(lines, |_| Vec::new()))?;
    let base = match base.and_then(|base| value_of(base, false)) {
        Some(base) => format!("base = {base}\n"),
        None => NO_BASE.to_owned(),
    };
    let rows = as_rows(lines);
    Ok(CommandsFile::read(format!("{HEAD}[run]\n{base}{rows}"))?)
}

/// The settings of `file` with the `lines`.
fn changed(file: &CommandsFile, lines: &[Line]) -> Result<CommandsFile, ChoiceRefused> {
    let by_hand = |why| ChoiceRefused::ByHand {
        why,
        lines: lines.to_vec(),
    };
    if let Some(line) = lines
        .iter()
        .find(|line| file.standing().is_in_file(line.part))
    {
        let why = CommandsFieldRefused::in_file(line.part);
        return Err(by_hand(ChangeRefused::Field(why)));
    }
    let draft = drafted(lines, |part| {
        let rows = file.named(part).enumerate();
        let rows = rows.map(|(at, (name, command))| RowDraft {
            was: Some(at),
            name: name.to_owned(),
            command: command.unwrap_or_default().to_owned(),
        });
        rows.collect()
    });
    file.changed(file.digest(), &wanted(draft)?)
        .map_err(by_hand)
}
