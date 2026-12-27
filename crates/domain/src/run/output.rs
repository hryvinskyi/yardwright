//! What the programs of a run printed: its agents, the project's checks and the commands around
//! them. All of it stays on the run's machine, a file for each program that was started. The machine
//! tells its owner the list of them and, when asked, a part of one.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::RunState;
use super::step::StepLine;

/// The number of an output in its run: from 1, in the order the programs were started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct OutputNumber(u32);

/// Why a number is no output's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the outputs of a run are numbered from 1")]
pub struct OutputNumberError;

impl OutputNumber {
    /// The first output of a run.
    pub const FIRST: Self = Self(1);

    /// The one after it.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    /// The number.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for OutputNumber {
    type Error = OutputNumberError;

    fn try_from(number: u32) -> Result<Self, Self::Error> {
        if number == 0 {
            Err(OutputNumberError)
        } else {
            Ok(Self(number))
        }
    }
}

impl From<OutputNumber> for u32 {
    fn from(number: OutputNumber) -> Self {
        number.0
    }
}

/// What a run was at when it started a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStage {
    /// Its tree was made ready.
    Preparing,
    /// The tree that is opened for its member was made ready.
    Opening,
    /// An agent worked on it.
    Implementing,
    /// The project's checks ran on the work.
    Checking,
    /// Another agent reviewed the work.
    Reviewing,
    /// The work was about to be published.
    Publishing,
}

impl OutputStage {
    /// The stage of a run in `state`. Commands that run once the work is approved belong to its
    /// publication.
    pub const fn of(state: RunState) -> Self {
        match state {
            RunState::Preparing => Self::Preparing,
            RunState::Implementing => Self::Implementing,
            RunState::Checking | RunState::Rechecking => Self::Checking,
            RunState::Reviewing => Self::Reviewing,
            RunState::Publishing
            | RunState::WaitingForCi
            | RunState::WaitingForAnswer
            | RunState::WaitingForPerson
            | RunState::Merged
            | RunState::Rejected
            | RunState::Answered
            | RunState::Failed
            | RunState::Stopped => Self::Publishing,
        }
    }
}

/// Which of what a program prints an output holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStream {
    /// All of it, in the order it came.
    All,
    /// What it answers with.
    Out,
    /// What it says beside that: its errors and warnings.
    Err,
}

/// How a program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputEnd {
    /// It succeeded.
    Passed,
    /// It failed.
    Failed,
    /// It failed, and it had to.
    ExpectedFailure,
    /// It succeeded where it had to fail.
    UnexpectedPass,
    /// Something other than the work made it fail: it said so, or it never came to judge the work.
    Disturbed,
    /// A person stopped it.
    Stopped,
    /// Its time was up.
    OutOfTime,
    /// Nobody saw it end: it could not be started or followed, or the process that followed it ended
    /// first.
    Unknown,
}

/// One output, without what is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOutput {
    /// Its number.
    pub number: OutputNumber,
    /// What was started: a check by its name in the project's settings, an agent by its own.
    pub program: StepLine,
    /// What the run was at.
    pub stage: OutputStage,
    /// The round of work it belongs to, from 1.
    pub round: u32,
    /// Which of what it printed this is.
    pub stream: OutputStream,
    /// How much was printed so far, in bytes.
    pub size: u64,
    /// Whether that is still on its machine: what an old run printed is deleted.
    pub is_kept: bool,
    /// When the program was started.
    #[serde(with = "time::serde::rfc3339")]
    pub began_at: OffsetDateTime,
    /// When it ended; `None` while it works, and when nobody saw it end.
    #[serde(with = "time::serde::rfc3339::option")]
    pub ended_at: Option<OffsetDateTime>,
    /// How it ended; `None` while it works.
    pub end: Option<OutputEnd>,
}

/// The outputs of a run, the one started first at the head.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<RunOutput>", into = "Vec<RunOutput>")]
pub struct RunOutputs(Vec<RunOutput>);

/// Why a list is not the outputs of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the outputs of a run are 200 at most, each with a number above that of the one before it")]
pub struct RunOutputsError;

impl RunOutputs {
    /// The most outputs that are told.
    pub const MAX: usize = 200;

    /// The last of `outputs`, as many as are told. The one that is `asked` for is among them wherever
    /// it stands.
    ///
    /// # Errors
    /// [`RunOutputsError`] when they are not in the order of their numbers.
    pub fn last_of(
        mut outputs: Vec<RunOutput>,
        asked: Option<OutputNumber>,
    ) -> Result<Self, RunOutputsError> {
        let mut too_many = outputs.len().saturating_sub(Self::MAX);
        outputs.retain(|one| {
            let gives_way = too_many > 0 && Some(one.number) != asked;
            too_many -= usize::from(gives_way);
            !gives_way
        });
        Self::try_from(outputs)
    }

    /// Every output.
    pub fn all(&self) -> &[RunOutput] {
        &self.0
    }
}

impl TryFrom<Vec<RunOutput>> for RunOutputs {
    type Error = RunOutputsError;

    fn try_from(outputs: Vec<RunOutput>) -> Result<Self, Self::Error> {
        let in_order = outputs
            .iter()
            .zip(outputs.iter().skip(1))
            .all(|(one, next)| one.number < next.number);
        if outputs.len() <= Self::MAX && in_order {
            Ok(Self(outputs))
        } else {
            Err(RunOutputsError)
        }
    }
}

impl From<RunOutputs> for Vec<RunOutput> {
    fn from(outputs: RunOutputs) -> Self {
        outputs.0
    }
}

/// Which part of an output is wanted. A place is a number of bytes from its beginning, as an earlier
/// part named it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputPlace {
    /// Its end.
    End,
    /// What comes before a place.
    Before(u64),
    /// What comes after a place.
    After(u64),
}

/// A part of an output that is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedOutput {
    /// The output.
    pub number: OutputNumber,
    /// Which part of it.
    pub place: OutputPlace,
}

/// A part of an output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PartFields", into = "PartFields")]
pub struct OutputPart {
    number: OutputNumber,
    from: u64,
    to: u64,
    text: String,
}

/// Why a text is no part of an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a part of an output is 256 KiB of it at most, and its text is no longer than that part")]
pub struct OutputPartError;

impl OutputPart {
    /// The most of an output that is told at once, in bytes.
    pub const MAX_BYTES: usize = 256 * 1024;

    /// How long the sign is that stands for a byte which is no text.
    const NO_TEXT: u64 = '\u{fffd}'.len_utf8() as u64;

    /// The part `bytes` make, which begins at `from`. A sign stands for what is no text.
    ///
    /// # Errors
    /// [`OutputPartError`] for more than is told at once.
    pub fn of(number: OutputNumber, from: u64, bytes: &[u8]) -> Result<Self, OutputPartError> {
        let length = u64::try_from(bytes.len()).map_err(|_| OutputPartError)?;
        PartFields {
            number,
            from,
            to: from.checked_add(length).ok_or(OutputPartError)?,
            text: String::from_utf8_lossy(bytes).into_owned(),
        }
        .try_into()
    }

    /// The output.
    pub const fn number(&self) -> OutputNumber {
        self.number
    }

    /// Where it begins, in bytes from the output's beginning.
    pub const fn starts_at(&self) -> u64 {
        self.from
    }

    /// Where it ends.
    pub const fn ends_at(&self) -> u64 {
        self.to
    }

    /// Its text.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// The parts of [`OutputPart`] as they are written down.
#[derive(Serialize, Deserialize)]
struct PartFields {
    number: OutputNumber,
    from: u64,
    to: u64,
    text: String,
}

impl TryFrom<PartFields> for OutputPart {
    type Error = OutputPartError;

    fn try_from(fields: PartFields) -> Result<Self, Self::Error> {
        let PartFields {
            number,
            from,
            to,
            text,
        } = fields;
        let length = to.checked_sub(from).ok_or(OutputPartError)?;
        let most = u64::try_from(Self::MAX_BYTES).unwrap_or(u64::MAX);
        let told = u64::try_from(text.len()).unwrap_or(u64::MAX);
        if length > most || told > length.saturating_mul(Self::NO_TEXT) {
            return Err(OutputPartError);
        }
        Ok(Self {
            number,
            from,
            to,
            text,
        })
    }
}

impl From<OutputPart> for PartFields {
    fn from(part: OutputPart) -> Self {
        Self {
            number: part.number,
            from: part.from,
            to: part.to,
            text: part.text,
        }
    }
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod tests;
