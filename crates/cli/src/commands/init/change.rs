//! What `yw init` writes, as it is shown before and after.

use std::collections::BTreeSet;

use serde::Serialize;
use yw_domain::run::commands::CommandsPart;
use yw_domain::run::story::{plain_line, seen_text};
use yw_run::RunKey;
use yw_run_local::{Decided, RunSettings, UsualBase};

use super::super::run::{COMPARES, Place, Surveyed, price_for};

/// What new settings say of the branch that work begins from.
pub(super) enum NewBase {
    Named(String),
    /// Nothing, for the reason and the advice that this holds.
    Unsaid(String),
}

impl NewBase {
    /// By what the checkout says.
    pub(super) fn of(usual: UsualBase) -> Self {
        let begins = RunSettings::BASE;
        let write = |remote: &str| {
            let base = format!("base = \"{remote}/<branch>\" under [run]");
            if begins.split_once('/').is_some_and(|(its, _)| its == remote) {
                format!(
                    "Runs begin from {begins} then. If work begins from another one, write that one there: {base}."
                )
            } else {
                format!("No run can begin until you write one there: {base}.")
            }
        };
        Self::Unsaid(match usual {
            UsualBase::Named { base, .. } if plain_line(&base) == base => return Self::Named(base),
            UsualBase::Named { remote, .. } => format!(
                "the first branch of {remote} has a name that cannot be shown as it is. {}",
                write(&remote)
            ),
            UsualBase::Unknown(remote) => format!(
                "this clone does not say which branch of {remote} is the first one. {}",
                write(&remote)
            ),
            UsualBase::AnyOf(remotes) => format!(
                "none of the remotes {} is called origin. No run can begin until you write a branch of one of them \
                 there: base = \"<remote>/<branch>\" under [run].",
                remotes.join(", ")
            ),
            UsualBase::NoRemote => {
                "this repository has no remote. No run can begin until you write a branch of it there: \
                 base = \"<branch>\" under [run]. Then a run that only answers can begin, and one that \
                 changes code needs a remote."
                    .to_owned()
            }
        })
    }

    /// The branch that the settings get.
    pub(super) fn named(&self) -> Option<&str> {
        match self {
            Self::Named(base) => Some(base),
            Self::Unsaid(_) => None,
        }
    }
}

/// The change of the settings.
#[derive(Serialize)]
pub(super) struct Change<'a> {
    /// The branch that work begins from, when new settings name it.
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<&'a str>,
    /// What a person reads of the base of new settings.
    #[serde(skip)]
    new_base: Option<&'a NewBase>,
    changes: Vec<Row<'a>>,
    /// Whether only the answers are kept.
    #[serde(skip)]
    is_of_answers: bool,
}

/// A row that the settings get, or that runs another command.
#[derive(Serialize)]
struct Row<'a> {
    part: CommandsPart,
    row: &'a str,
    /// What it ran before.
    #[serde(skip_serializing_if = "Option::is_none")]
    was: Option<&'a str>,
    command: &'a str,
}

impl<'a> Change<'a> {
    /// What was `decided`, with the base of settings that are new.
    pub(super) fn of(decided: &'a Decided, new_base: Option<&'a NewBase>) -> Self {
        let rows = decided.lines.iter().map(|line| Row {
            part: line.part,
            row: &line.name,
            was: line.was.as_deref(),
            command: &line.command,
        });
        Self {
            base: new_base.and_then(NewBase::named),
            new_base,
            changes: rows.collect(),
            is_of_answers: decided.settings.is_none() && decided.answers.is_some(),
        }
    }

    /// What is about to be written to the `place`.
    pub(super) fn text(&self, place: &Place, surveyed: &Surveyed) -> String {
        if self.is_of_answers {
            return "The run settings stay as they are. yw remembers what you said, and proposes a command that you \
                    left out again only when the project says something else."
                .to_owned();
        }
        let path = place.settings.display();
        let mut lines = vec![if surveyed.file.is_some() {
            format!("This changes in {path}:")
        } else {
            format!("This goes into {path}, for you and this machine alone:")
        }];
        lines.extend(self.new_base.map(|base| match base {
            NewBase::Named(base) => format!("  + base: {}", plain_line(base)),
            NewBase::Unsaid(why) => format!("  No base goes into it, for {why}"),
        }));
        for row in &self.changes {
            let place = format!("{}, {}", row.part.as_str(), plain_line(row.row));
            if let Some(was) = row.was {
                lines.push(format!("  - {place}: {}", plain_line(was)));
            }
            lines.push(format!("  + {place}: {}", plain_line(row.command)));
        }
        seen_text(&lines.join("\n"))
    }

    /// What was done at the `place`, which stops the runs `in_the_way`.
    pub(super) fn done(&self, place: &Place, in_the_way: &BTreeSet<RunKey>) -> String {
        if self.is_of_answers {
            return "Your answers are kept.".to_owned();
        }
        if self.changes.is_empty() {
            return "There is nothing to change in the run settings.".to_owned();
        }
        let path = place.settings.display();
        let price = price_for(in_the_way, COMPARES);
        seen_text(&format!(
            "Written to {path}. yw run preflight says whether a run can start here now.{price}"
        ))
    }
}
