//! What the member who runs a run keeps of it, beside what its machine reports: the name they gave it, a
//! note, whether it stays at the top of their runs or is put away, and how much of it they saw.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::turn::{RunStands, RunTurn};
use crate::text::{has_control, hides_or_breaks, string_value, written};

/// The name a member gave a run of theirs: one line of 1 to 80 characters, each of which shows, as the
/// whole project reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunName(String);

/// Why a text is not such a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the name of a run is one line of 1 to 80 characters, with no invisible ones")]
pub struct RunNameError;

impl RunName {
    /// The most characters.
    pub const MAX_CHARS: usize = 80;

    /// Parses a name, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`RunNameError`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, RunNameError> {
        let name = value.trim();
        let fits = !name.is_empty() && name.chars().count() <= Self::MAX_CHARS;
        if fits && !has_control(name) && !name.contains(hides_or_breaks) {
            Ok(Self(name.to_owned()))
        } else {
            Err(RunNameError)
        }
    }
}

string_value!(RunName, RunNameError);

/// A note a member wrote to themself about a run: 1 to 4000 characters after trimming, with no control
/// characters but line breaks and tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunNote(String);

/// Why a text is not such a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a note about a run is 1 to 4000 characters, with no control characters but line breaks and tabs"
)]
pub struct RunNoteError;

impl RunNote {
    /// The most characters.
    pub const MAX_CHARS: usize = 4000;

    /// Parses a note, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`RunNoteError`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, RunNoteError> {
        written(text, Self::MAX_CHARS)
            .map(|text| Self(text.to_owned()))
            .ok_or(RunNoteError)
    }
}

string_value!(RunNote, RunNoteError);

/// What its member keeps of a run. One nobody marked has nothing of all this.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunMarks {
    /// The name they gave it; every member of the project reads it.
    pub name: Option<RunName>,
    /// What they wrote to themself about it.
    pub note: Option<RunNote>,
    /// Whether it stays at the top of their runs.
    pub pinned: bool,
    /// The turn of the run they put away; `None` when they put none away. A run that went on since is
    /// among their runs again, also once it is over anew.
    pub archived_seq: Option<u64>,
    /// The last turn of the run they saw.
    pub seen_seq: u64,
}

/// What a member changes of their marks on a run; what is `None` stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarksChange {
    /// The name, or none in its place.
    pub name: Option<Option<RunName>>,
    /// The note, or none in its place.
    pub note: Option<Option<RunNote>>,
    /// Whether it stays at the top.
    pub pinned: Option<bool>,
    /// Whether it is put away.
    pub archived: Option<bool>,
}

/// A run that goes on is not put away: whoever runs it would lose sight of work that holds its item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the run goes on; only one that is over is put into the archive")]
pub struct RunNotOver;

impl RunMarks {
    /// What a member other than the one who keeps the marks reads of them: the name.
    #[must_use]
    pub fn as_read_by_others(self) -> Self {
        Self {
            name: self.name,
            ..Self::default()
        }
    }

    /// Whether the run, which stands as `turn` says, is put away.
    pub fn is_archived(&self, turn: RunTurn) -> bool {
        turn.stands == RunStands::Over && self.archived_seq.is_some_and(|away| turn.seq <= away)
    }

    /// Whether the run began to wait for its member, or was over, after they last looked. What they put
    /// away is not new to them, and neither is a run that works again.
    pub fn is_new(&self, turn: RunTurn) -> bool {
        turn.stands != RunStands::Works && turn.seq > self.seen_seq && !self.is_archived(turn)
    }

    /// The marks after `change`, on a run that stands as `turn` says.
    ///
    /// # Errors
    /// [`RunNotOver`] when the change puts away a run that goes on.
    pub fn changed(self, change: MarksChange, turn: RunTurn) -> Result<Self, RunNotOver> {
        let archived_seq = match change.archived {
            None => self.archived_seq,
            Some(false) => None,
            Some(true) if turn.stands == RunStands::Over => Some(turn.seq),
            Some(true) => return Err(RunNotOver),
        };
        Ok(Self {
            name: change.name.unwrap_or(self.name),
            note: change.note.unwrap_or(self.note),
            pinned: change.pinned.unwrap_or(self.pinned),
            archived_seq,
            seen_seq: self.seen_seq,
        })
    }

    /// The marks once their member saw the run as it stood at the turn `shown`. One seen before says
    /// nothing, and neither does one that `turn`, where the run stands, has not come to.
    #[must_use]
    pub fn seen(self, shown: u64, turn: RunTurn) -> Self {
        Self {
            seen_seq: self.seen_seq.max(shown.min(turn.seq)),
            ..self
        }
    }
}
