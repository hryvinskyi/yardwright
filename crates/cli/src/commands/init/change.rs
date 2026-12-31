//! What `yw init` writes, as it is shown before and after.

use std::collections::BTreeSet;

use serde::Serialize;
use yw_domain::run::commands::CommandsPart;
use yw_domain::run::story::{plain_line, seen_text};
use yw_run::RunKey;
use yw_run_local::Decided;

use super::super::run::{COMPARES, Place, Surveyed, price_for};

/// The change of the settings.
#[derive(Serialize)]
pub(super) struct Change<'a> {
    /// The branch that work begins from, when new settings name it.
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<&'a str>,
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
    pub(super) fn of(decided: &'a Decided, base: Option<&'a str>) -> Self {
        let rows = decided.lines.iter().map(|line| Row {
            part: line.part,
            row: &line.name,
            was: line.was.as_deref(),
            command: &line.command,
        });
        Self {
            base,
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
        if let Some(base) = self.base {
            lines.push(format!("  + base: {}", plain_line(base)));
        }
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
