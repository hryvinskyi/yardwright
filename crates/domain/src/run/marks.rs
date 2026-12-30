//! What the member who runs a run keeps of it, beside what its machine reports: the names they gave it
//! and its sessions, a note, whether it stays at the top of their runs or is put away, and how much of it
//! they saw.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::sessions::{RunSessions, SessionNumber};
use super::turn::{RunStands, RunTurn};
use crate::text::{has_control, hides_or_breaks, string_value, written};

/// The name a member gave a run of theirs, or one of its sessions: one line of 1 to 80 characters, each
/// of which shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunName(String);

/// Why a text is not such a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "the name of a run or of a session is one line of 1 to 80 characters, with no invisible ones"
)]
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

/// The names a member gave to sessions of a run of theirs, by the numbers of the sessions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionNames(BTreeMap<SessionNumber, RunName>);

impl SessionNames {
    /// Every name, by the number of its session.
    pub const fn all(&self) -> &BTreeMap<SessionNumber, RunName> {
        &self.0
    }

    /// The names of those that are among `sessions`. A run that came from another server has its names
    /// before its machine tells of its sessions there.
    #[must_use]
    pub fn shown_with(&self, sessions: &RunSessions) -> Self {
        let named = self.0.iter().filter(|(number, _)| sessions.has(**number));
        Self(
            named
                .map(|(number, name)| (*number, name.clone()))
                .collect(),
        )
    }

    /// The names once each session among `changed` has the one beside it, or none.
    fn with(mut self, changed: BTreeMap<SessionNumber, Option<RunName>>) -> Self {
        for (number, name) in changed {
            match name {
                Some(name) => self.0.insert(number, name),
                None => self.0.remove(&number),
            };
        }
        self
    }
}

/// What its member keeps of a run. One nobody marked has nothing of all this.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunMarks {
    /// The name they gave it; every member of the project reads it.
    pub name: Option<RunName>,
    /// The names they gave to its sessions.
    pub session_names: SessionNames,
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

/// What a member changes of their marks on a run; what it does not name stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarksChange {
    /// The name, or none in its place.
    pub name: Option<Option<RunName>>,
    /// The names of these sessions of the run, or none in their place; every other session keeps its
    /// own.
    pub session_names: BTreeMap<SessionNumber, Option<RunName>>,
    /// The note, or none in its place.
    pub note: Option<Option<RunNote>>,
    /// Whether it stays at the top.
    pub pinned: Option<bool>,
    /// Whether it is put away.
    pub archived: Option<bool>,
}

/// Why a member's marks on a run stay as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum MarksRefused {
    /// A run that goes on is not put away: whoever runs it would lose sight of work that holds its
    /// item.
    #[error("the run goes on; only one that is over is put into the archive")]
    NotOver,
    /// The run has not told of a session of that number.
    #[error("the run names no session of that number")]
    UnknownSession,
}

impl RunMarks {
    /// What a member other than the one who keeps the marks reads of them: the name of the run, and not
    /// those of its sessions.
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

    /// The marks after `change`, on a run that stands as `turn` says and told of these `sessions`. A
    /// name is taken back whether or not there is one, and also from a session the run does not name.
    /// Either all of the change is made or none of it.
    ///
    /// # Errors
    /// [`MarksRefused`] when the change puts away a run that goes on, or gives a name to a session that
    /// the run does not name.
    pub fn changed(
        self,
        change: MarksChange,
        turn: RunTurn,
        sessions: Option<&RunSessions>,
    ) -> Result<Self, MarksRefused> {
        let archived_seq = match change.archived {
            None => self.archived_seq,
            Some(false) => None,
            Some(true) if turn.stands == RunStands::Over => Some(turn.seq),
            Some(true) => return Err(MarksRefused::NotOver),
        };
        let is_known = |number| sessions.is_some_and(|sessions| sessions.has(number));
        let mut named = change.session_names.iter();
        if named.any(|(number, name)| name.is_some() && !is_known(*number)) {
            return Err(MarksRefused::UnknownSession);
        }
        Ok(Self {
            name: change.name.unwrap_or(self.name),
            session_names: self.session_names.with(change.session_names),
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
