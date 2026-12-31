//! What a person answered to proposals, as a file keeps it.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_discovery::Proposal;
use yw_domain::run::commands::CommandsPart;

use super::part_of;

/// The form of the file.
const VERSION: i64 = 1;

const HEAD: &str = "\
# What was answered to `yw init` in this checkout, so that it does not ask the same again.
";

/// What a proposal became in the settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Taken {
    pub(super) row: String,
    pub(super) command: String,
    /// Whether the person gave the command, and not the project.
    #[serde(rename = "own", default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) is_own: bool,
}

/// The answer to a proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Answer {
    /// The part that the proposal was for.
    pub(super) part: CommandsPart,
    /// The other reader of the project that made it; none when the look did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) by: Option<String>,
    pub(super) root: String,
    pub(super) kind: String,
    pub(super) name: String,
    /// The commands that it named.
    pub(super) proposed: Vec<String>,
    /// `None` when the person decided against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) taken: Option<Taken>,
}

impl Answer {
    pub(super) fn new(proposal: &Proposal, taken: Option<Taken>) -> Self {
        let commands = proposal.commands.iter();
        Self {
            part: part_of(proposal.stage),
            by: proposal.by.clone(),
            root: proposal.root.clone(),
            kind: proposal.kind.clone(),
            name: proposal.name.clone(),
            proposed: commands.map(|command| command.text.clone()).collect(),
            taken,
        }
    }

    /// Whether `proposal` names the same commands.
    pub(super) fn is_to(&self, proposal: &Proposal) -> bool {
        let commands = proposal.commands.iter().map(|command| &command.text);
        self.proposed.iter().eq(commands)
    }

    /// Whether `proposal` is for the same package.
    fn is_beside(&self, proposal: &Proposal) -> bool {
        self.part == part_of(proposal.stage)
            && self.by == proposal.by
            && self.root == proposal.root
            && self.kind == proposal.kind
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    version: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    answers: Vec<Answer>,
}

/// What was answered in a checkout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answers(pub(super) Vec<Answer>);

/// Why the answers are not known, as the end of a sentence that begins with their file.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AnswersUnread {
    #[error("was written by a newer yw: update this one")]
    Newer,
    #[error("is not written as yw writes it: {0}")]
    Malformed(String),
}

impl Answers {
    /// The answers that `text` keeps.
    ///
    /// # Errors
    /// [`AnswersUnread`] when it is of another form.
    pub fn read(text: &str) -> Result<Self, AnswersUnread> {
        let malformed = |error: toml::de::Error| AnswersUnread::Malformed(error.message().into());
        let table: toml::Table = text.parse().map_err(malformed)?;
        let version = table.get("version").and_then(toml::Value::as_integer);
        if version.is_some_and(|version| version > VERSION) {
            return Err(AnswersUnread::Newer);
        }
        let written: Written = table.try_into().map_err(malformed)?;
        Ok(Self(written.answers))
    }

    /// The text that keeps them.
    ///
    /// # Errors
    /// The failure to write it.
    pub fn text(&self) -> Result<String, toml::ser::Error> {
        let written = Written {
            version: VERSION,
            answers: self.0.clone(),
        };
        Ok(format!("{HEAD}{}", toml::to_string(&written)?))
    }

    /// What was answered to each of the `proposals`, and the answers to none of them. A proposal has the
    /// answer to its command. One that names another command now has the answer to its name, where the
    /// package has just one proposal and one answer of that name.
    pub(super) fn to(&self, proposals: &[Proposal]) -> (Vec<Option<&Answer>>, Vec<&Answer>) {
        let mut left: Vec<&Answer> = self.0.iter().collect();
        let mut take = |sought: &dyn Fn(&Answer) -> bool| {
            let at = left.iter().position(|answer| sought(answer))?;
            Some(left.remove(at))
        };
        let mut answered: Vec<_> = proposals
            .iter()
            .map(|proposal| {
                take(&|answer| {
                    let mut commands = proposal.commands.iter();
                    answer.is_beside(proposal)
                        && commands.any(|command| answer.proposed.contains(&command.text))
                })
            })
            .collect();
        for (proposal, answer) in proposals.iter().zip(&mut answered) {
            let is_alike =
                |other: &Answer| other.is_beside(proposal) && other.name == proposal.name;
            let answers = left.iter().filter(|other| is_alike(other)).count();
            let is_so_too = |other: &&Proposal| {
                (
                    other.stage,
                    &other.by,
                    &other.root,
                    &other.kind,
                    &other.name,
                ) == (
                    proposal.stage,
                    &proposal.by,
                    &proposal.root,
                    &proposal.kind,
                    &proposal.name,
                )
            };
            let alike = proposals.iter().filter(is_so_too).count();
            if answer.is_none() && (answers, alike) == (1, 1) {
                let at = left.iter().position(|other| is_alike(other));
                *answer = at.map(|at| left.remove(at));
            }
        }
        (answered, left)
    }
}
