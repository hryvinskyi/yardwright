//! How a project joins and checks its changes: the file `release.toml` in the repository's git directory.
//!
//! The file names commands that run as the person. It lies where no change can carry it.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::Deserialize;
use thiserror::Error;

use yw_candidate::{Scenario, ScenarioError, Step};
use yw_domain::paths::PathGlobError;
use yw_domain::proposal::{NotProposalWords, ProposedCandidate};
use yw_domain::run::tools::{ToolsFault, VariableName};
use yw_domain::settings::parse_duration;

use super::publication::{PublicationTable, ReleasePublication};

/// Why the file cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ReleaseError {
    /// The text is not the tables asked for.
    #[error("{said}")]
    Form {
        /// What the reader says of it, with the line of the file as it stands there.
        said: String,
        /// The number of that line, from 1, when it is known.
        line: Option<usize>,
    },
    /// It names no candidate.
    #[error(
        "candidates is required: a [[candidates]] table for each way to join changes and check them"
    )]
    NoCandidates,
    /// Two candidates have one name.
    #[error("two candidates are named '{0}'")]
    SameName(String),
    /// A name cannot be used.
    #[error(
        "'{0}' is no name: it is one line without a space at either end, and begins with no '-'"
    )]
    Name(String),
    /// Something is wrong with one candidate.
    #[error("the candidate '{candidate}': {fault}")]
    Candidate {
        /// Its name.
        candidate: String,
        /// What is wrong.
        fault: CandidateFault,
    },
}

/// What is wrong with one candidate of the file.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CandidateFault {
    /// What the changes are joined to is told in two ways, or in none.
    #[error("it has either a base or a base_tag, and not both")]
    WhichBase,
    /// The base is no ref, or the pattern none for tags.
    #[error("'{0}' is no {1}")]
    Base(String, &'static str),
    /// It is not said who gets the result.
    #[error("recipient '{0}' is no name of who gets the result")]
    Recipient(String),
    /// Nothing could be tried.
    #[error("trials is 1 at least")]
    NoTrials,
    /// A time is none.
    #[error("{what} '{text}' is a duration above zero like '40m'")]
    Time {
        /// What it is for.
        what: String,
        /// What stands there.
        text: String,
    },
    /// A command has no name or is empty.
    #[error("every command has a name of one line and something to run")]
    EmptyCommand,
    /// A program that is plugged in is to judge the changes.
    #[error(
        "the check '{0}' names an extension. Those judge the work of a run; name a command here"
    )]
    Extension(String),
    /// A variable cannot have the name.
    #[error("the variable '{name}': {why}")]
    Variable {
        /// The name.
        name: String,
        /// The rule for one.
        why: ToolsFault,
    },
    /// A text for a person is none.
    #[error("{key}: {why}")]
    Words {
        /// The key.
        key: &'static str,
        /// The rule for one.
        why: NotProposalWords,
    },
    /// A pattern for files is none.
    #[error("the files '{glob}' of by_hand: {why}")]
    Files {
        /// What stands there.
        glob: String,
        /// The rule for one.
        why: PathGlobError,
    },
    /// Work is left to a person for no file.
    #[error("every by_hand names files")]
    NoFiles,
    /// More work is left to a person than a proposal holds.
    #[error(
        "by_hand stands there more than {} times",
        ProposedCandidate::MOST_BY_HAND
    )]
    TooMuchByHand,
    /// The commands make no scenario.
    #[error(transparent)]
    Scenario(#[from] ScenarioError),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    candidates: Vec<CandidateTable>,
}

/// One way to join changes and check them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CandidateTable {
    /// What a person calls it. No two candidates have the same name.
    name: String,
    /// What the changes are joined to, like `origin/main`. Either this or `base_tag`.
    base: Option<String>,
    /// A pattern for tags, like `v*`: the changes are joined to the last release, which is the tag of that
    /// kind with the highest version. A word that means a version is only tried out makes it lower:
    /// `v2.0-rc.1`, `v2.0b1` and `v2.0-next.3` are lower than `v2.0`. Higher is one with a word for what comes
    /// after a release, like `v2.0-p1` or `v2.0-hotfix1`, with a number, like `v2.0-1`, or with anything behind
    /// a `+`. Single letters count by the alphabet: `v1.1b` comes after `v1.1a`. With a word that is not known,
    /// the later tag is the one that holds the commit of the other.
    base_tag: Option<String>,
    /// Who gets the result, in a word of the project's own: a shared test build, a release.
    recipient: String,
    /// How many trials with commands one check may make. 25 when not set.
    trials: Option<u32>,
    /// How long all trials of one check may take together, like `6h`. `2h` when not set.
    timeout: Option<String>,
    /// The names of the variables of your terminal that `prepare` and `checks` get beside the ones that all
    /// runs pass on. These commands run the code of the changes.
    #[serde(default)]
    variables: Vec<String>,
    /// Whether every trial starts from a new tree. Otherwise one finds what git ignores of the trial
    /// before.
    #[serde(default)]
    clean: bool,
    /// What lists the changes. Without this table they are named when the check starts.
    changes: Option<ChangesTable>,
    /// What makes the tree ready before the checks, in this order.
    #[serde(default)]
    prepare: Vec<StepTable>,
    /// What judges the changes, in this order. One at least.
    #[serde(default)]
    checks: Vec<StepTable>,
    /// What publishes the candidate once it is approved. Without this table it is checked and not
    /// published.
    publication: Option<PublicationTable>,
}

/// The command that lists the changes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangesTable {
    /// The command, run by `sh` at the top of the checkout. It prints the changes as JSON.
    command: String,
    /// The names of the variables of your terminal that it gets, and that no other command does.
    #[serde(default)]
    variables: Vec<String>,
}

/// A command on what the changes make together.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepTable {
    /// What a person calls it. No two commands of a candidate have the same name.
    name: String,
    /// The command, run by `sh` at the top of the tree. It passes when it exits with status 0.
    command: Option<String>,
    /// How long it may take, like `40m`. One that takes longer has failed. Only the time of all trials
    /// bounds it when not set.
    timeout: Option<String>,
    /// Refused here. A program that is plugged in judges the work of a run, and no candidate.
    extension: Option<toml::Value>,
    /// Refused here, as `extension` is.
    settings: Option<toml::Value>,
}

/// What changes are joined to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseBase {
    /// What this ref is at.
    Ref(String),
    /// The tag that fits this pattern and has the highest version.
    Tag(String),
}

/// The command that lists the changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangesCommand {
    /// What `sh` runs.
    pub command: String,
    /// The variables that it alone gets.
    pub variables: Vec<String>,
}

/// One way in which the project joins changes and checks them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseScenario {
    /// What a person calls it.
    pub name: String,
    /// What the changes are joined to.
    pub base: ReleaseBase,
    /// Who gets the result.
    pub recipient: String,
    /// How many trials with commands one check may make.
    pub trials: u32,
    /// How long they may take together.
    pub time: Duration,
    /// What lists the changes; none where a person names them.
    pub changes: Option<ChangesCommand>,
    /// What checks them.
    pub checked_by: Scenario,
    /// How they are published; none where that is not yw's to do.
    pub publication: Option<ReleasePublication>,
}

/// The file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseFile {
    scenarios: Vec<ReleaseScenario>,
}

impl ReleaseFile {
    /// What it is called, beside the file of the runs.
    pub const NAME: &'static str = "release.toml";

    /// Reads the text of the file.
    ///
    /// # Errors
    /// [`ReleaseError`] naming the first rule broken.
    pub fn parse(text: &str) -> Result<Self, ReleaseError> {
        let file: File = toml::from_str(text).map_err(|error| ReleaseError::Form {
            said: error.to_string(),
            line: error.span().and_then(|span| line_at(text, span.start)),
        })?;
        if file.candidates.is_empty() {
            return Err(ReleaseError::NoCandidates);
        }
        let mut names = BTreeSet::new();
        let mut scenarios = Vec::with_capacity(file.candidates.len());
        for table in file.candidates {
            let name = table.name.clone();
            if !is_line(&name) || name.starts_with('-') {
                return Err(ReleaseError::Name(name));
            }
            if !names.insert(name.clone()) {
                return Err(ReleaseError::SameName(name));
            }
            let scenario = table.parse().map_err(|fault| ReleaseError::Candidate {
                candidate: name,
                fault,
            })?;
            scenarios.push(scenario);
        }
        Ok(Self { scenarios })
    }

    /// The one of this name.
    pub fn named(&self, name: &str) -> Option<&ReleaseScenario> {
        self.scenarios.iter().find(|one| one.name == name)
    }

    /// All of them, in the order of the file.
    pub fn scenarios(&self) -> &[ReleaseScenario] {
        &self.scenarios
    }

    /// What there is, in the order of the file.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.scenarios.iter().map(|one| one.name.as_str())
    }
}

impl CandidateTable {
    /// How many trials one check makes that says nothing of it.
    const TRIALS: u32 = 25;

    /// How long they take together then.
    const TIME: Duration = Duration::from_secs(2 * 60 * 60);

    fn parse(self) -> Result<ReleaseScenario, CandidateFault> {
        let base = match (self.base, self.base_tag) {
            (Some(base), None) if is_word(&base) => ReleaseBase::Ref(base),
            (Some(base), None) => {
                return Err(CandidateFault::Base(base, "ref to join changes to"));
            }
            (None, Some(tag)) if is_word(&tag) => ReleaseBase::Tag(tag),
            (None, Some(tag)) => return Err(CandidateFault::Base(tag, "pattern for tags")),
            (None, None) | (Some(_), Some(_)) => return Err(CandidateFault::WhichBase),
        };
        if !is_line(&self.recipient) {
            return Err(CandidateFault::Recipient(self.recipient));
        }
        let trials = self.trials.unwrap_or(Self::TRIALS);
        if trials == 0 {
            return Err(CandidateFault::NoTrials);
        }
        let time = self.timeout.map(|text| time("timeout", text)).transpose()?;
        let names = variables(self.variables)?;
        let checked_by = Scenario::new(
            steps(self.prepare)?,
            steps(self.checks)?,
            self.clean,
            names.iter().map(ToString::to_string).collect(),
        )?;
        Ok(ReleaseScenario {
            name: self.name,
            base,
            recipient: self.recipient,
            trials,
            time: time.unwrap_or(Self::TIME),
            changes: self.changes.map(ChangesTable::parse).transpose()?,
            checked_by,
            publication: self.publication.map(PublicationTable::parse).transpose()?,
        })
    }
}

impl ChangesTable {
    fn parse(self) -> Result<ChangesCommand, CandidateFault> {
        if self.command.trim().is_empty() {
            return Err(CandidateFault::EmptyCommand);
        }
        let names = variables(self.variables)?;
        Ok(ChangesCommand {
            command: self.command,
            variables: names.iter().map(ToString::to_string).collect(),
        })
    }
}

impl StepTable {
    fn parse(self) -> Result<Step, CandidateFault> {
        if self.extension.is_some() || self.settings.is_some() {
            return Err(CandidateFault::Extension(self.name));
        }
        let command = self.command.filter(|command| !command.trim().is_empty());
        let (true, Some(command)) = (is_line(&self.name), command) else {
            return Err(CandidateFault::EmptyCommand);
        };
        let what = format!("the timeout of '{}'", self.name);
        let time = self.timeout.map(|text| time(&what, text)).transpose()?;
        Ok(Step {
            name: self.name,
            command,
            timeout_ms: time.map(|time| u64::try_from(time.as_millis()).unwrap_or(u64::MAX)),
        })
    }
}

fn steps(tables: Vec<StepTable>) -> Result<Vec<Step>, CandidateFault> {
    tables.into_iter().map(StepTable::parse).collect()
}

pub(super) fn variables(names: Vec<String>) -> Result<Vec<VariableName>, CandidateFault> {
    let parsed = names.into_iter().map(|name| {
        VariableName::parse(&name).map_err(|why| CandidateFault::Variable { name, why })
    });
    parsed.collect()
}

/// The time that `text` says `what` has.
pub(super) fn time(what: &str, text: String) -> Result<Duration, CandidateFault> {
    let time = parse_duration(&text).ok();
    let time = time.and_then(|time| Duration::try_from(time).ok());
    let time = time.filter(|time| !time.is_zero());
    time.ok_or_else(|| CandidateFault::Time {
        what: what.to_owned(),
        text,
    })
}

/// The number of the line of `text` that the byte `at` is in, from 1.
fn line_at(text: &str, at: usize) -> Option<usize> {
    Some(text.get(..at)?.matches('\n').count() + 1)
}

/// Whether `text` is one line that says something, with no space at either end.
fn is_line(text: &str) -> bool {
    !text.is_empty() && text.trim() == text && !text.chars().any(char::is_control)
}

/// Whether git can be given `text` where it expects a ref or a pattern.
fn is_word(text: &str) -> bool {
    is_line(text) && !text.starts_with('-') && !text.chars().any(char::is_whitespace)
}

#[cfg(test)]
#[path = "scenario_tests.rs"]
mod tests;
