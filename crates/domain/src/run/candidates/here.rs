//! What a checkout has of candidates: the scenarios they are made by, those that are kept, and what is at
//! work.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::lists::{FirstOf, ShortLine};
use crate::ids::ProposalId;
use crate::item::SendingKey;
use crate::proposal::{CandidateDigest, ProposalWords, ProposedName};
use crate::run::bounded::at_most;
use crate::run::foreign_line::ForeignLine;
use crate::run::tools::VariableName;
use crate::text::{is_slug, string_value};

/// What is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidatesHere {
    /// Where the records lie. Two checkouts of one machine with the same place share all that is told here.
    pub place: RecordsPlace,
    /// The scenarios of the checkout.
    pub scenarios: Scenarios,
    /// The candidates whose records were written last, and one that was asked about: [`Self::MAX_KEPT`] at most.
    /// Those that were read come first, the last begun at the top, and behind them those that cannot be read.
    #[serde(deserialize_with = "at_most::<{ CandidatesHere::MAX_KEPT }, _, _>")]
    pub kept: Vec<KeptCandidate>,
    /// Whether more are kept than are told.
    pub has_more: bool,
    /// What was begun from the browser, the last first: [`Self::MAX_PROCESSES`] at most.
    #[serde(deserialize_with = "at_most::<{ CandidatesHere::MAX_PROCESSES }, _, _>")]
    pub processes: Vec<CandidateProcess>,
    /// Whether a command is at work on the candidates that nobody began from the browser. The candidate that
    /// it checks is [`Standing::Checking`] once it is known.
    pub is_busy_in_terminal: bool,
}

impl CandidatesHere {
    /// The most candidates that are told: the newest twenty, and one that was asked about.
    pub const MAX_KEPT: usize = 21;

    /// The most processes.
    pub const MAX_PROCESSES: usize = 50;
}

/// What tells the place of records from others on the same machine: 24 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RecordsPlace(String);

/// The text is no such place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a place of records is 24 digits of 0-9 and a-f")]
pub struct RecordsPlaceError;

impl RecordsPlace {
    const DIGITS: usize = 24;

    /// Parses a place.
    ///
    /// # Errors
    /// [`RecordsPlaceError`].
    pub fn parse(text: &str) -> Result<Self, RecordsPlaceError> {
        let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        (text.len() == Self::DIGITS && text.bytes().all(is_digit))
            .then(|| Self(text.to_owned()))
            .ok_or(RecordsPlaceError)
    }
}

string_value!(RecordsPlace, RecordsPlaceError);

/// The ways to join changes and check them that the checkout's file names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scenarios {
    /// These.
    Told(FirstOf<OfferedScenario, 50>),
    /// There is no such file.
    NoFile,
    /// The file is not valid or cannot be read, and why.
    Unusable(ProposalWords),
}

/// One way to join changes and check them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedScenario {
    /// What it is called.
    pub name: ProposedName,
    /// What the changes are joined to.
    pub base: OfferedBase,
    /// Who gets the result.
    pub recipient: ForeignLine,
    /// Whether a command of the project names the changes.
    pub lists_changes: bool,
    /// What the checks are called. What they execute is not told.
    pub checks: FirstOf<ShortLine, 20>,
    /// How many trials it has at most.
    pub trials: u32,
    /// How many minutes it has at most, rounded up.
    pub minutes: u32,
    /// Whether what passes can be published.
    pub publication: OfferedPublication,
    /// The variables it names that the listener does not have.
    pub lacks: LackingVariables,
}

/// What the changes of a scenario are joined to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferedBase {
    /// The commit of a ref.
    Ref(ForeignLine),
    /// The last version among the tags of a pattern.
    Tag(ForeignLine),
}

/// Whether what a scenario makes can be published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferedPublication {
    /// The file names no way to publish it.
    None,
    /// From the terminal alone.
    Terminal,
    /// From the browser as well.
    Browser,
}

/// Names of variables that are not set where the listener runs, by what needs them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LackingVariables {
    /// The command that names the changes.
    pub changes: FirstOf<VariableName, 30>,
    /// The commands that check them.
    pub checks: FirstOf<VariableName, 30>,
    /// The program that publishes them.
    pub publication: FirstOf<VariableName, 30>,
}

/// A candidate that is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeptCandidate {
    /// Its record was read.
    Read {
        /// The candidate.
        candidate: CandidateDigest,
        /// The scenario it was made by.
        name: ForeignLine,
        /// Who gets it.
        recipient: ForeignLine,
        /// When its first trial began.
        #[serde(with = "time::serde::rfc3339")]
        began_at: OffsetDateTime,
        /// What is known of it.
        standing: Standing,
        /// How many trials ended.
        trials: u32,
        /// How many it may take.
        most_trials: u32,
        /// Whether it passed and there is a way to publish it.
        may_be_proposed: bool,
    },
    /// Its record cannot be read.
    Unreadable {
        /// The candidate.
        candidate: CandidateDigest,
        /// Why.
        why: ForeignLine,
    },
}

/// What is known of a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    /// It is being checked now.
    Checking,
    /// Its check stopped before anything was known.
    Open,
    /// Its changes join, and every check passes on the result.
    Passed,
    /// What the check needed was not there.
    NoAnswer,
    /// A failure was there, and then not, on the same commits.
    Unsteady,
    /// The base fails without any of the changes.
    BaseFails,
    /// Its changes break it.
    Broken,
}

/// Something that was begun from the browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateProcess {
    /// The key under which it was asked for.
    pub key: SendingKey,
    /// What it does.
    pub kind: ProcessKind,
    /// The candidate; `None` while its changes are being put together.
    pub candidate: Option<CandidateDigest>,
    /// The proposal that it makes or publishes, once that is known.
    pub proposal: Option<ProposalId>,
    /// When it began.
    #[serde(with = "time::serde::rfc3339")]
    pub began_at: OffsetDateTime,
    /// Where it stands.
    pub state: ProcessState,
}

/// What a process does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessKind {
    /// It joins changes and checks them.
    Check,
    /// It checks a candidate once more.
    Again,
    /// It puts a candidate before those who may approve it.
    Propose,
    /// It publishes one.
    Publish,
    /// It writes on work items what the changes do.
    Tell,
    /// It deletes what is kept of a candidate.
    Remove,
}

/// Where a process stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProcessState {
    /// It is at work.
    Runs,
    /// It came to its end. A check did so with any verdict.
    Done,
    /// It did not do what it was asked for.
    Refused(Said),
    /// Nobody knows what came of it.
    Unsure {
        /// What it said last, when it said anything.
        said: Option<Said>,
    },
}

/// What a process says of its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// The cause in a stable form.
    pub code: WhyCode,
    /// The cause for a person.
    pub words: ProposalWords,
}

/// A cause in a stable form: 1 to 64 lowercase letters, digits and `_`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WhyCode(String);

/// The text is no such code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a code is 1 to 64 lowercase letters, digits and '_', starting with a letter or digit")]
pub struct WhyCodeError;

impl WhyCode {
    /// The longest code, in characters.
    pub const MAX_CHARS: usize = 64;

    /// Parses a code.
    ///
    /// # Errors
    /// [`WhyCodeError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, WhyCodeError> {
        is_slug(text, Self::MAX_CHARS, &['_'])
            .then(|| Self(text.to_owned()))
            .ok_or(WhyCodeError)
    }
}

string_value!(WhyCode, WhyCodeError);
