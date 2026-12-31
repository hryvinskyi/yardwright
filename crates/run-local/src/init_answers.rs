//! What a look at a project proposes, beside the run settings of its checkout and what a person answered
//! before. Texts come in and go out here; nothing reads or writes a file.

mod deciding;
mod digest;
mod kept;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use yw_discovery::{Proposal, Stage, free_name};
use yw_domain::run::commands::{CommandsPart, NamedCommand, NamedCommands};

use crate::commands_file::CommandsFile;
use kept::Answer;

pub use deciding::{ChoiceRefused, Decided, Line, as_rows};
pub use kept::{Answers, AnswersUnread};

/// The parts of the settings in which the row of a proposal can stand.
const PARTS: [CommandsPart; 3] = [
    CommandsPart::Prepare,
    CommandsPart::Checks,
    CommandsPart::BeforePush,
];

/// How a proposal stands to the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stands {
    New,
    /// The person decided against it.
    LeftOut,
    /// Its row runs what the project says, or what the person set in its place.
    There {
        command: String,
    },
    /// Its row runs what the project said before.
    Changed {
        command: String,
    },
    /// Its row runs what the person wrote, and it is not known whether they still want that.
    Yours {
        command: String,
    },
}

/// A proposal beside what is there already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub proposal: Proposal,
    pub stands: Stands,
    /// The part of its row.
    pub part: CommandsPart,
    /// The name of its row, which nothing else in the part has.
    pub row: String,
    /// Whether it is taken when the person says nothing about it.
    pub is_marked: bool,
    /// Whether the person set the command of its row.
    is_own: bool,
}

/// A row of the settings that runs what the project does not name any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotNamed {
    pub part: CommandsPart,
    pub row: String,
    pub command: String,
}

/// All that a look proposes for the settings of a checkout.
#[derive(Debug)]
pub struct Offers<'a> {
    file: Option<&'a CommandsFile>,
    /// What counts of what was answered to each proposal.
    answered: Vec<Option<&'a Answer>>,
    /// What counts of what was answered to proposals that are not here.
    unasked: Vec<&'a Answer>,
    answers: &'a Answers,
    pub all: Vec<Offer>,
    pub not_named: Vec<NotNamed>,
    /// How many would be marked if a part could hold more rows.
    pub without_room: usize,
}

#[derive(Clone, Copy)]
struct Row<'a> {
    part: CommandsPart,
    name: &'a str,
    command: &'a str,
}

/// The first row that is `sought`, and first one in `part`.
fn row_in<'a>(
    rows: &[Row<'a>],
    part: CommandsPart,
    sought: impl Fn(&Row<'a>) -> bool,
) -> Option<Row<'a>> {
    let found = rows.iter().filter(|row| sought(row));
    found.min_by_key(|row| row.part != part).copied()
}

const fn part_of(stage: Stage) -> CommandsPart {
    match stage {
        Stage::Prepare => CommandsPart::Prepare,
        Stage::Check => CommandsPart::Checks,
    }
}

fn says(proposal: &Proposal, command: &str) -> bool {
    proposal.commands.iter().any(|one| one.text == command)
}

/// How `proposal` stands, with the row that it has.
fn standing<'a>(
    proposal: &Proposal,
    answer: Option<&Answer>,
    rows: &[Row<'a>],
    is_of_another: impl Fn(&Row<'a>) -> bool,
) -> (Stands, Option<Row<'a>>) {
    let part = part_of(proposal.stage);
    let runs = |sought: &dyn Fn(&str) -> bool| {
        let row = row_in(rows, part, |row| sought(row.command))?;
        Some((row, row.command.to_owned()))
    };
    if let Some((row, command)) = runs(&|command| says(proposal, command)) {
        return (Stands::There { command }, Some(row));
    }
    let Some(answer) = answer else {
        return (Stands::New, None);
    };
    let is_same = answer.is_to(proposal);
    if let Some(taken) = &answer.taken {
        if let Some((row, command)) = runs(&|command| command == taken.command) {
            let stands = match (taken.is_own, is_same) {
                (true, true) => Stands::There { command },
                (true, false) => Stands::Yours { command },
                (false, _) => Stands::Changed { command },
            };
            return (stands, Some(row));
        }
        let its = row_in(rows, part, |row| {
            row.name == taken.row && !is_of_another(row)
        });
        if let Some(row) = its {
            let command = row.command.to_owned();
            return (Stands::Yours { command }, Some(row));
        }
    }
    let stands = if is_same {
        Stands::LeftOut
    } else {
        Stands::New
    };
    (stands, None)
}

impl<'a> Offers<'a> {
    /// The `proposals` beside the `file` of the run settings, if there is one, and the `answers`. Of what other
    /// readers of the project proposed before, only those in `told_by` can say that it is gone.
    pub fn of(
        proposals: Vec<Proposal>,
        told_by: &[String],
        file: Option<&'a CommandsFile>,
        answers: &'a Answers,
    ) -> Self {
        let mut rows = Vec::new();
        let mut names = BTreeSet::new();
        for part in PARTS {
            for (name, command) in file.into_iter().flat_map(|file| file.named(part)) {
                names.insert((part, name.to_owned()));
                rows.extend(command.map(|command| Row {
                    part,
                    name,
                    command,
                }));
            }
        }
        let is_proposed = |row: &Row<'_>| proposals.iter().any(|one| says(one, row.command));
        // What was taken into settings that are gone is as good as never answered.
        let counts = |answer: &&Answer| file.is_some() || answer.taken.is_none();
        let (answered, unasked) = answers.to(&proposals);
        let answered: Vec<_> = answered
            .into_iter()
            .map(|answer| answer.filter(counts))
            .collect();
        let unasked: Vec<_> = unasked.into_iter().filter(counts).collect();
        let not_named = unasked
            .iter()
            .filter(|answer| answer.by.as_ref().is_none_or(|by| told_by.contains(by)))
            .filter_map(|answer| {
                let taken = answer.taken.as_ref()?;
                let row = row_in(&rows, answer.part, |row| {
                    row.command == taken.command && !is_proposed(row)
                })?;
                Some(NotNamed {
                    part: row.part,
                    row: row.name.to_owned(),
                    command: taken.command.clone(),
                })
            })
            .collect();
        let stood: Vec<_> = proposals
            .iter()
            .zip(&answered)
            .map(|(proposal, answer)| (*answer, standing(proposal, *answer, &rows, is_proposed)))
            .collect();
        let mut offers = Vec::with_capacity(proposals.len());
        for (proposal, (answer, (stands, row))) in proposals.into_iter().zip(stood) {
            let part = row.map_or(part_of(proposal.stage), |row| row.part);
            let name = row.map_or_else(
                || {
                    let is_taken = |name: &str| names.contains(&(part, name.to_owned()));
                    let longest = NamedCommand::MAX_NAME_CHARS;
                    free_name(&proposal.row, &proposal.kind, longest, is_taken)
                },
                |row| row.name.to_owned(),
            );
            names.insert((part, name.clone()));
            let is_shown_whole = proposal.runs.iter().all(|runs| runs.more == 0);
            offers.push(Offer {
                is_marked: match &stands {
                    Stands::New => file.is_none() && answer.is_none() && proposal.is_recommended,
                    Stands::Changed { .. } => {
                        proposal.commands.len() == 1
                            && proposal.by.is_none()
                            && is_shown_whole
                            && file.is_none_or(|file| !file.standing().is_in_file(part))
                    }
                    Stands::LeftOut | Stands::There { .. } | Stands::Yours { .. } => false,
                },
                is_own: match &stands {
                    // What was not taken from the project the person wrote, though it is the same.
                    Stands::There { command } => answer
                        .and_then(|answer| answer.taken.as_ref())
                        .is_none_or(|taken| taken.is_own || taken.command != *command),
                    Stands::Yours { .. } => true,
                    Stands::New | Stands::LeftOut | Stands::Changed { .. } => false,
                },
                proposal,
                stands,
                part,
                row: name,
            });
        }
        let without_room = if file.is_none() {
            keep_to_the_room(&mut offers)
        } else {
            0
        };
        Self {
            file,
            answered,
            unasked,
            answers,
            all: offers,
            not_named,
            without_room,
        }
    }

    /// The first `most` of them, for a person who is shown no more. The others are neither taken nor decided
    /// against, and what was answered to them stays.
    #[must_use]
    pub fn first(mut self, most: usize) -> Self {
        self.all.truncate(most);
        let others = self.answered.drain(self.all.len()..);
        self.unasked.extend(others.flatten());
        self
    }
}

/// Leaves no more offers marked than a part holds, first those that a workflow runs and then those nearest
/// to the top; how many are not marked for that.
fn keep_to_the_room(offers: &mut [Offer]) -> usize {
    let mut without = 0;
    for part in PARTS {
        let mut marked: Vec<&mut Offer> = offers
            .iter_mut()
            .filter(|offer| offer.is_marked && offer.part == part)
            .collect();
        marked.sort_by_key(|offer| {
            let proposal = &offer.proposal;
            let depth = proposal.root.split('/').filter(|name| !name.is_empty());
            (!proposal.in_workflow, depth.count())
        });
        for offer in marked.into_iter().skip(NamedCommands::MAX) {
            offer.is_marked = false;
            without += 1;
        }
    }
    without
}
