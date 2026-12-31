//! The turns of a run, each the work of its agent from an assignment to a finished answer, and how its
//! person goes back to one of them. The talk of a run and the work in its files are two lines: a run that
//! goes back without its files leaves the talk after that turn, and the work stays.

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::sessions::SessionNumber;

/// Why a number is not that of a turn or of a return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the turns and the returns of a run are numbered from 1")]
pub struct NumberedFromOne;

/// The number of a turn in its run: 1 for the first, and one more for each after it, whatever session it
/// was in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TurnNumber(NonZeroU32);

impl TurnNumber {
    /// The number `number`.
    ///
    /// # Errors
    /// [`NumberedFromOne`] for 0.
    pub fn new(number: u32) -> Result<Self, NumberedFromOne> {
        NonZeroU32::new(number).map(Self).ok_or(NumberedFromOne)
    }

    /// The number itself.
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// The number of a return, which is one time that its person had the run go back: 1 for the first, and one
/// more for each after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReturnNumber(NonZeroU32);

impl ReturnNumber {
    /// The number `number`.
    ///
    /// # Errors
    /// [`NumberedFromOne`] for 0.
    pub fn new(number: u32) -> Result<Self, NumberedFromOne> {
        NonZeroU32::new(number).map(Self).ok_or(NumberedFromOne)
    }

    /// The number itself.
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// Where a run goes back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PlaceFields", into = "PlaceFields")]
pub enum GoBackTo {
    /// Where it was when this turn had ended.
    After(TurnNumber),
    /// Where it was before this return.
    Before(ReturnNumber),
}

/// Why something names no place to go back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a run goes back to one place: to the end of a turn, or to where it was before a return")]
pub struct GoBackToError;

/// The wish to go back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "GoBackFields", into = "GoBackFields")]
pub struct GoBack {
    /// Where to.
    pub to: GoBackTo,
    /// Whether the files become what they were there too.
    pub files: bool,
}

/// Whether the files can become again what they were at an earlier place of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnFiles {
    /// They can.
    Can,
    /// Work of others came into the branch since, which would be undone with it. It stands for any answer
    /// not known here too: files that may not be had are not offered.
    #[serde(other)]
    OthersCameIn,
}

/// One turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTurn {
    /// Its number.
    pub number: TurnNumber,
    /// The session it was in.
    pub session: SessionNumber,
    /// When it ended.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Whether the files can become again what they were then.
    pub files: TurnFiles,
    /// Whether the run went back before it, and its agent goes on without the talk of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_talk: bool,
    /// Whether the run went back before it with the files, which hold its work no longer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_work: bool,
}

/// One time that the person of a run had it go back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReturn {
    /// Its number.
    pub number: ReturnNumber,
    /// When the run went back.
    pub at: OffsetDateTime,
    /// Where to.
    pub to: GoBackTo,
    /// Whether the files were to become what they were there too.
    pub files: bool,
    /// Whether the files can become again what they were before it.
    pub files_before: TurnFiles,
}

/// The last turns and the last returns of a run: each numbered upwards, and every return to a turn that
/// had ended or to before an earlier return.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TurnsFields", into = "TurnsFields")]
pub struct RunTurns {
    turns: Vec<AgentTurn>,
    returns: Vec<RunReturn>,
}

/// Why two lists are not the turns and the returns of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RunTurnsError {
    /// They are not in order, or a return leads to what was not there yet.
    #[error(
        "the turns and the returns of a run are each numbered upwards, and a return leads to a turn or a return before it"
    )]
    OutOfOrder,
    /// A return leads to two places.
    #[error(transparent)]
    Place(#[from] GoBackToError),
}

impl RunTurns {
    /// The most turns that are kept, and the most returns.
    pub const MAX: usize = 50;

    /// The last [`Self::MAX`] of these `turns` and of these `returns`, the first ones first. What a return
    /// leads to may be older than that.
    ///
    /// # Errors
    /// [`RunTurnsError::OutOfOrder`] when numbers do not go up, and when a return leads to a turn after all
    /// of these or to a return that is not before it.
    pub fn new(turns: Vec<AgentTurn>, returns: Vec<RunReturn>) -> Result<Self, RunTurnsError> {
        let last = turns.last().map(|turn| turn.number);
        let leads_back = |one: &RunReturn| match one.to {
            GoBackTo::After(turn) => last.is_some_and(|last| turn <= last),
            GoBackTo::Before(earlier) => earlier < one.number,
        };
        let is_in_order = turns.is_sorted_by(|one, next| one.number < next.number)
            && returns.is_sorted_by(|one, next| one.number < next.number)
            && returns.iter().all(leads_back);
        if !is_in_order {
            return Err(RunTurnsError::OutOfOrder);
        }
        Ok(Self {
            turns: last_of(turns),
            returns: last_of(returns),
        })
    }

    /// The turns, the first one first.
    pub fn all(&self) -> &[AgentTurn] {
        &self.turns
    }

    /// The returns, the first one first.
    pub fn returns(&self) -> &[RunReturn] {
        &self.returns
    }
}

fn last_of<T>(mut list: Vec<T>) -> Vec<T> {
    let before = list.len().saturating_sub(RunTurns::MAX);
    list.split_off(before)
}

/// What became of the files when a run went back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilesWentBack {
    /// They are again what they were there.
    Brought,
    /// They were to be what they were there, and were that already.
    Same,
    /// They stayed as they were, as nobody asked for them. It stands for any end not known here too, as it
    /// says least of the files.
    #[serde(other)]
    Kept,
}

/// A place as it travels, for a reader that passes over what else is said of it.
#[derive(Serialize, Deserialize)]
struct PlaceFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn: Option<TurnNumber>,
    #[serde(default, rename = "return", skip_serializing_if = "Option::is_none")]
    before: Option<ReturnNumber>,
}

impl PlaceFields {
    /// The place they name; `None` for one of a kind not known here.
    const fn named(&self) -> Result<Option<GoBackTo>, GoBackToError> {
        match (self.turn, self.before) {
            (Some(turn), None) => Ok(Some(GoBackTo::After(turn))),
            (None, Some(before)) => Ok(Some(GoBackTo::Before(before))),
            (None, None) => Ok(None),
            (Some(_), Some(_)) => Err(GoBackToError),
        }
    }
}

impl TryFrom<PlaceFields> for GoBackTo {
    type Error = GoBackToError;

    fn try_from(fields: PlaceFields) -> Result<Self, Self::Error> {
        fields.named()?.ok_or(GoBackToError)
    }
}

impl From<GoBackTo> for PlaceFields {
    fn from(to: GoBackTo) -> Self {
        let (turn, before) = match to {
            GoBackTo::After(turn) => (Some(turn), None),
            GoBackTo::Before(before) => (None, Some(before)),
        };
        Self { turn, before }
    }
}

/// The wish to go back as it travels. A field that is not known is refused: the run would go back without
/// it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoBackFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn: Option<TurnNumber>,
    #[serde(default, rename = "return", skip_serializing_if = "Option::is_none")]
    before: Option<ReturnNumber>,
    files: bool,
}

impl TryFrom<GoBackFields> for GoBack {
    type Error = GoBackToError;

    fn try_from(fields: GoBackFields) -> Result<Self, Self::Error> {
        let GoBackFields {
            turn,
            before,
            files,
        } = fields;
        let to = PlaceFields { turn, before }.try_into()?;
        Ok(Self { to, files })
    }
}

impl From<GoBack> for GoBackFields {
    fn from(back: GoBack) -> Self {
        let PlaceFields { turn, before } = back.to.into();
        Self {
            turn,
            before,
            files: back.files,
        }
    }
}

/// The turns and the returns as they travel.
#[derive(Serialize, Deserialize)]
struct TurnsFields {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    turns: Vec<AgentTurn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    returns: Vec<ReturnFields>,
}

/// A return as it travels.
#[derive(Serialize, Deserialize)]
struct ReturnFields {
    number: ReturnNumber,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    to: PlaceFields,
    files: bool,
    files_before: TurnFiles,
}

impl TryFrom<TurnsFields> for RunTurns {
    type Error = RunTurnsError;

    /// A return to a place of a kind that a newer yw knows is passed over: nobody here can name it.
    fn try_from(fields: TurnsFields) -> Result<Self, Self::Error> {
        let mut returns = Vec::with_capacity(fields.returns.len());
        for told in fields.returns {
            if let Some(to) = told.to.named()? {
                returns.push(RunReturn {
                    number: told.number,
                    at: told.at,
                    to,
                    files: told.files,
                    files_before: told.files_before,
                });
            }
        }
        Self::new(fields.turns, returns)
    }
}

impl From<RunTurns> for TurnsFields {
    fn from(turns: RunTurns) -> Self {
        let told = |one: RunReturn| ReturnFields {
            number: one.number,
            at: one.at,
            to: one.to.into(),
            files: one.files,
            files_before: one.files_before,
        };
        Self {
            turns: turns.turns,
            returns: turns.returns.into_iter().map(told).collect(),
        }
    }
}
