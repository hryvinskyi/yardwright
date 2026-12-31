//! Work items: how they are keyed, titled and created, the facts an importer reports about them,
//! and the item aggregate with its fields, order, stage, holds, links, evidence and the item it is
//! part of.

mod aggregate;
mod error;
mod file;
mod hint;
mod hold;
mod link;
mod note;
mod opening;
mod parent;
mod qa;
mod rank;
mod reaction;
mod reference;
mod repository;
mod sending_key;
mod stage;
mod values;

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::area::QualifiedArea;
use crate::text::{has_control, is_slug, string_value};

pub use aggregate::{
    FieldChange, FieldEdit, Item, ItemChanges, ItemField, ItemState, Queued, placement,
};
pub use error::ItemError;
pub use file::{
    AttachedFile, FileKind, FileName, FilePlace, FileRefused, FileRoom, FileSize, NoteFiles,
    ReadSize, SizeUnit,
};
pub use hint::{DroppedHint, HintDropped, HintResolution, resolve_hint};
pub use hold::{
    DeploymentContents, Fact, Hold, HoldKind, ItemMilestone, LiftReason, Lifts, NeedsPerson,
    Reaches, UntilCommit, UntilItem, WaitFor, wait_for,
};
pub use link::{Link, LinkKind, SimilarAnswer};
pub use note::{Note, NoteOrigin, NoteRefused, NoteText, StaysBecause};
pub use opening::{ClaimOpening, ItemShut, claim_opening};
pub use parent::{ParentRefused, Subtask, SubtaskCount, after_merge, may_be_part};
pub use qa::{PullHead, QaOutcome, QaReport, QaResult, QaStanding};
pub use rank::Rank;
pub use reaction::Reaction;
pub use reference::{ExternalRef, ExternalRefError, ItemKey};
pub use repository::{CreateRefused, ItemRepository, decide_create_item};
pub use sending_key::SendingKey;
pub use stage::{Stage, moves_stage, returns_work, stage_after};
pub use values::{
    ChangeReason, DropReason, Environment, EnvironmentName, Environments, Evidence, EvidenceDigest,
    HoldText, Listed, ModuleName, Modules, NameList, QaSummary, Severity, Summary, WorkType,
    WorkTypes,
};

/// A work item's title: 1 to 200 characters after trimming, with no control characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Title(String);

/// Why a text is not a title.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TitleError {
    /// The trimmed text is empty or longer than 200 characters, or has control characters.
    #[error("a title is 1 to 200 characters with no control characters")]
    Malformed,
}

impl Title {
    /// Parses a title, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`TitleError::Malformed`] when the trimmed text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, TitleError> {
        let value = value.trim();
        if value.is_empty() || value.chars().count() > 200 || has_control(value) {
            return Err(TitleError::Malformed);
        }
        Ok(Self(value.to_owned()))
    }

    /// `Issue #<number>`: the title of an item made from an issue whose own title gives none.
    pub(crate) fn of_issue(number: u64) -> Self {
        Self(format!("Issue #{number}"))
    }
}

string_value!(Title, TitleError);

/// Where a work item stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    /// Nobody holds it.
    Open,
    /// A member holds it.
    Claimed,
    /// Completed.
    Done,
    /// Given up.
    Dropped,
}

impl ItemStatus {
    /// The stable name (`open`, `claimed`, `done`, `dropped`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Claimed => "claimed",
            Self::Done => "done",
            Self::Dropped => "dropped",
        }
    }
}

/// How soon an item should be picked up: 0 to 4, lower is sooner; 2 when nothing says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Priority(u8);

/// Why a number is not a priority.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PriorityError {
    /// The number is above 4.
    #[error("a priority is a whole number from 0 (soonest) to 4")]
    OutOfRange,
}

impl Priority {
    /// The soonest priority.
    pub const HIGHEST: u8 = 0;
    /// The latest priority.
    pub const LOWEST: u8 = 4;

    /// The priority of this number.
    ///
    /// # Errors
    /// [`PriorityError::OutOfRange`] above 4.
    pub fn new(value: u8) -> Result<Self, PriorityError> {
        if value <= Self::LOWEST {
            Ok(Self(value))
        } else {
            Err(PriorityError::OutOfRange)
        }
    }

    /// The number.
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl Default for Priority {
    fn default() -> Self {
        Self(2)
    }
}

impl fmt::Display for Priority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TryFrom<u8> for Priority {
    type Error = PriorityError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<Priority> for u8 {
    fn from(value: Priority) -> u8 {
        value.0
    }
}

/// The state an outside tracker shows an item in (its board's column, `Todo`), carried as it is:
/// 1 to 40 characters after trimming, with no control characters. Its only meaning is whether it
/// equals, exactly, one of the states a project's settings list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SourceStatus(String);

/// Why a text is not a tracker's state.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SourceStatusError {
    /// The trimmed text is empty or longer than 40 characters, or has control characters.
    #[error("a tracker state is 1 to 40 characters with no control characters")]
    Malformed,
}

impl SourceStatus {
    /// Parses a tracker's state, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`SourceStatusError::Malformed`] when the trimmed text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, SourceStatusError> {
        let value = value.trim();
        if value.is_empty() || value.chars().count() > 40 || has_control(value) {
            return Err(SourceStatusError::Malformed);
        }
        Ok(Self(value.to_owned()))
    }
}

string_value!(SourceStatus, SourceStatusError);

/// The name of the outside source an importer reads items from (`board`): 1 to 64 characters,
/// lowercase letters, digits, `.`, `_` and `-`, starting with a letter or digit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SourceId(String);

/// Why a text is not a source's name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SourceIdError {
    /// The text breaks the name's character rules.
    #[error(
        "a source name is 1 to 64 characters: lowercase letters, digits, '.', '_' and '-', starting with a letter or digit"
    )]
    Malformed,
}

impl SourceId {
    /// Parses a source's name.
    ///
    /// # Errors
    /// [`SourceIdError::Malformed`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, SourceIdError> {
        if is_slug(value, 64, &['.', '_', '-']) {
            Ok(Self(value.to_owned()))
        } else {
            Err(SourceIdError::Malformed)
        }
    }
}

string_value!(SourceId, SourceIdError);

/// The facts about an item an importer supplies: its title, the areas it will probably touch, how
/// soon it should be done, the tracker's own state of it, and whether the tracker closed it.
///
/// `closed` is the tracker's word, and a closed item leaves the ready list. The claim standing on
/// it is completed by the import of its own source: a batch naming that source that reports it
/// closed, listed or carried as a blocker, or a complete one that leaves it out. A closed blocker
/// of another source or of none, or an item reported closed by a batch naming no source, is only
/// marked closed, and its claim stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemMeta {
    /// The title.
    pub title: Title,
    /// The areas the work will probably touch. Advisory: no claim declares them.
    pub areas_hint: BTreeSet<QualifiedArea>,
    /// How soon.
    pub priority: Priority,
    /// The tracker's state, as it shows it.
    pub source_status: Option<SourceStatus>,
    /// Whether the tracker closed the item.
    pub closed: bool,
}

impl ItemMeta {
    /// The facts of a new item that only has a title.
    pub fn titled(title: Title) -> Self {
        Self {
            title,
            areas_hint: BTreeSet::new(),
            priority: Priority::default(),
            source_status: None,
            closed: false,
        }
    }
}

#[cfg(test)]
mod aggregate_tests;
#[cfg(test)]
mod hold_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod rank_tests;
#[cfg(test)]
mod stage_tests;
#[cfg(test)]
mod values_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_has_one_name_wherever_it_is_written() {
        for (status, name) in [
            (ItemStatus::Open, "open"),
            (ItemStatus::Claimed, "claimed"),
            (ItemStatus::Done, "done"),
            (ItemStatus::Dropped, "dropped"),
        ] {
            assert_eq!(status.as_str(), name);
            assert_eq!(serde_json::to_value(status).unwrap(), name);
        }
    }

    #[test]
    fn a_priority_is_zero_to_four_and_two_by_default() {
        assert_eq!(Priority::default().get(), 2);
        for value in 0..=4 {
            assert_eq!(Priority::new(value).unwrap().get(), value);
        }
        assert_eq!(Priority::new(5), Err(PriorityError::OutOfRange));
        assert!(serde_json::from_str::<Priority>("7").is_err());
        assert_eq!(
            serde_json::to_string(&Priority::new(1).unwrap()).unwrap(),
            "1"
        );
    }

    #[test]
    fn a_tracker_state_and_a_source_name_are_bounded() {
        assert_eq!(SourceStatus::parse("  Todo ").unwrap().as_str(), "Todo");
        assert!(SourceStatus::parse(&"s".repeat(40)).is_ok());
        assert!(SourceStatus::parse(&"s".repeat(41)).is_err());
        assert!(SourceStatus::parse("").is_err());
        assert!(SourceStatus::parse("In\nReview").is_err());
        assert!(SourceId::parse("board").is_ok());
        assert!(SourceId::parse("Board").is_err());
        assert!(SourceId::parse("").is_err());
    }

    #[test]
    fn title_table() {
        let cases: &[(&str, Option<&str>)] = &[
            ("Fix the invoice rounding", Some("Fix the invoice rounding")),
            ("  padded  ", Some("padded")),
            ("", None),
            ("   ", None),
            ("tab\tinside", None),
            (&"t".repeat(201), None),
        ];
        for (text, expected) in cases {
            assert_eq!(
                Title::parse(text).ok().as_ref().map(Title::as_str),
                *expected,
                "{text:?}"
            );
        }
        assert!(Title::parse(&"t".repeat(200)).is_ok());
    }
}
