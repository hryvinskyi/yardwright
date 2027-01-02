//! A managed run as its machine reports it: where it stands, which claims its work is under, and
//! which of two reports is the later one.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use crate::ids::ItemId;
use crate::item::SendingKey;
use crate::text::{has_control, is_slug, one_line, string_value};

pub mod agents;
pub mod ask;
mod bounded;
pub mod candidates;
pub mod changes;
pub mod commands;
pub mod conflicts;
pub mod copied;
pub mod deletion;
pub mod drift;
pub mod foreign_line;
mod helpers;
mod in_pull;
mod kept;
mod kept_steps;
pub mod listener;
pub mod listing;
pub mod machine_ask;
pub mod machine_check;
pub mod machine_pipelines;
pub mod machine_project;
pub mod machine_want;
pub mod marks;
pub mod order;
pub mod output;
pub mod pipeline;
pub mod questions;
pub mod sessions;
pub mod setup;
pub mod spending;
pub mod start_point;
pub mod starts;
pub mod step;
pub mod story;
pub mod tools;
pub mod tree;
pub mod tree_files;
pub mod turn;
pub mod turns;
mod typed;
pub mod view;
pub mod wishes;
pub mod words;

use drift::PullDrift;
pub use helpers::{HelperNews, HelperWord, RunHelper};
pub use in_pull::{OpenRun, PullTaken};
pub use kept::{KeptRun, run_of_claim};
pub use kept_steps::KeptSteps;
use listener::RunMachine;
use pipeline::PipelinePlace;
use sessions::RunSessions;
use spending::RunSpending;
use start_point::Began;
use story::PublishedStory;

#[cfg(test)]
mod agents_tests;
#[cfg(test)]
mod candidates_tests;
#[cfg(test)]
mod copied_tests;
#[cfg(test)]
mod deletion_tests;
#[cfg(test)]
mod drift_tests;
#[cfg(test)]
mod in_pull_tests;
#[cfg(test)]
mod listener_tests;
#[cfg(test)]
mod listing_tests;
#[cfg(test)]
mod machine_ask_tests;
#[cfg(test)]
mod marks_tests;
#[cfg(test)]
mod order_tests;
#[cfg(test)]
mod pipeline_tests;
#[cfg(test)]
mod questions_tests;
#[cfg(test)]
mod sessions_tests;
#[cfg(test)]
mod setup_tests;
#[cfg(test)]
mod start_point_tests;
#[cfg(test)]
mod starts_tests;
#[cfg(test)]
mod story_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tree_files_tests;
#[cfg(test)]
mod turns_tests;
#[cfg(test)]
mod view_tests;
#[cfg(test)]
mod wishes_tests;
#[cfg(test)]
mod words_tests;

/// A run's key: made on the machine it runs on, given to its agents in their environment, and the
/// name of its directory there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunKey(String);

/// Why a text is not a run's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RunKeyError {
    /// The text is not 1 to 32 lowercase letters, digits and `-`, starting with a letter or digit.
    #[error(
        "a run's key is 1 to 32 lowercase letters, digits and '-', starting with a letter or digit"
    )]
    Malformed,
}

impl RunKey {
    /// The longest key, in characters.
    pub const MAX_CHARS: usize = 32;

    /// What a key yw made starts with, and how many hexadecimal digits follow it.
    const MADE: (&str, usize) = ("r-", 12);

    /// Parses a key.
    ///
    /// # Errors
    /// [`RunKeyError::Malformed`] for a text that could not be a file name everywhere.
    pub fn parse(text: &str) -> Result<Self, RunKeyError> {
        if is_slug(text, Self::MAX_CHARS, &['-']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(RunKeyError::Malformed)
        }
    }

    /// Whether the key has the form of those yw makes: `r-` and twelve lowercase hexadecimal
    /// digits.
    pub fn is_made(&self) -> bool {
        let (prefix, digits) = Self::MADE;
        self.0.strip_prefix(prefix).is_some_and(|rest| {
            rest.len() == digits
                && rest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
    }
}

string_value!(RunKey, RunKeyError);

/// The key of the hold that puts the item of `run` before its person once the run has answered. The
/// hold is known by it, so asking for it again makes no second one.
pub fn answered_hold_key(run: &RunKey) -> SendingKey {
    SendingKey::of_the_answer_of(run)
}

/// Where a run stands, as everybody may know it: the state alone, without the questions, the pull
/// request or the failure that go with it on its machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// Its tree and its claim are being made ready.
    Preparing,
    /// An agent works on it.
    Implementing,
    /// The project's checks run on the agent's work.
    Checking,
    /// The checks run again, because the work or its base changed since.
    Rechecking,
    /// Another agent reviews the work.
    Reviewing,
    /// Approved work is pushed and opened as a pull request.
    Publishing,
    /// The forge's checks judge the published work.
    WaitingForCi,
    /// Its agent asked something, and waits for the person who runs it.
    WaitingForAnswer,
    /// Its pull request waits for a person's decision.
    WaitingForPerson,
    /// Its pull request was merged.
    Merged,
    /// Its pull request was closed without a merge.
    Rejected,
    /// It answered in words, as its pipeline asks, and changed nothing.
    Answered,
    /// It ended before it had done what it was for.
    Failed,
    /// A person stopped it.
    Stopped,
}

/// The text names no state of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("that is not a state of a run")]
pub struct UnknownRunState;

impl RunState {
    /// Every state.
    pub const ALL: [Self; 14] = [
        Self::Preparing,
        Self::Implementing,
        Self::Checking,
        Self::Rechecking,
        Self::Reviewing,
        Self::Publishing,
        Self::WaitingForCi,
        Self::WaitingForAnswer,
        Self::WaitingForPerson,
        Self::Merged,
        Self::Rejected,
        Self::Answered,
        Self::Failed,
        Self::Stopped,
    ];

    /// The stable name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Implementing => "implementing",
            Self::Checking => "checking",
            Self::Rechecking => "rechecking",
            Self::Reviewing => "reviewing",
            Self::Publishing => "publishing",
            Self::WaitingForCi => "waiting_for_ci",
            Self::WaitingForAnswer => "waiting_for_answer",
            Self::WaitingForPerson => "waiting_for_person",
            Self::Merged => "merged",
            Self::Rejected => "rejected",
            Self::Answered => "answered",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }

    /// Parses a state by its stable name.
    ///
    /// # Errors
    /// [`UnknownRunState`] for any other text.
    pub fn parse(text: &str) -> Result<Self, UnknownRunState> {
        Self::ALL
            .into_iter()
            .find(|state| state.name() == text)
            .ok_or(UnknownRunState)
    }

    /// Whether nothing more happens in the run.
    pub const fn is_over(self) -> bool {
        matches!(turn::RunStands::of(self, false), turn::RunStands::Over)
    }
}

impl fmt::Display for RunState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// How many of a run's checks passed when they last ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TallyFields", into = "TallyFields")]
pub struct ChecksTally {
    passed: u32,
    total: u32,
}

/// Two numbers that count no checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a tally counts one check at least, and no more passed than ran")]
pub struct InvalidTally;

impl ChecksTally {
    /// The tally of `total` checks of which `passed` succeeded.
    ///
    /// # Errors
    /// [`InvalidTally`] when no check ran, or more passed than ran.
    pub const fn new(passed: u32, total: u32) -> Result<Self, InvalidTally> {
        if total == 0 || passed > total {
            return Err(InvalidTally);
        }
        Ok(Self { passed, total })
    }

    /// How many passed.
    pub const fn passed(self) -> u32 {
        self.passed
    }

    /// How many ran.
    pub const fn total(self) -> u32 {
        self.total
    }
}

/// A tally as it travels.
#[derive(Serialize, Deserialize)]
struct TallyFields {
    passed: u32,
    total: u32,
}

impl TryFrom<TallyFields> for ChecksTally {
    type Error = InvalidTally;

    fn try_from(fields: TallyFields) -> Result<Self, Self::Error> {
        Self::new(fields.passed, fields.total)
    }
}

impl From<ChecksTally> for TallyFields {
    fn from(tally: ChecksTally) -> Self {
        Self {
            passed: tally.passed,
            total: tally.total,
        }
    }
}

/// Why a run stopped or waits, in one line, for the person who runs it alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunReason(String);

/// Why a text is no reason of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a run's reason is one line of 1 to 500 characters")]
pub struct RunReasonError;

impl RunReason {
    /// The longest reason, in characters.
    pub const MAX_CHARS: usize = 500;

    /// Parses a reason, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`RunReasonError`] for an empty text, one too long, and one of more than one line.
    pub fn parse(text: &str) -> Result<Self, RunReasonError> {
        let text = text.trim();
        if text.is_empty() || has_control(text) || text.chars().count() > Self::MAX_CHARS {
            return Err(RunReasonError);
        }
        Ok(Self(text.to_owned()))
    }

    /// The reason `text` gives, on one line and cut to the longest a reason may be; `None` when it
    /// says nothing.
    pub fn of(text: &str) -> Option<Self> {
        one_line(text, Self::MAX_CHARS).map(Self)
    }
}

string_value!(RunReason, RunReasonError);

/// An item a run works on, and the claim it took on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunItem {
    /// The item.
    pub item: ItemId,
    /// When the run's claim on it was taken, as the server answered; `None` before there is one.
    #[serde(with = "time::serde::rfc3339::option", default)]
    pub claimed_at: Option<OffsetDateTime>,
}

/// The items of one run, the one it was started for first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<RunItem>", into = "Vec<RunItem>")]
pub struct RunItems(Vec<RunItem>);

/// Why a list is not what a run works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a run works on 1 to 20 items, each named once")]
pub struct RunItemsError;

impl RunItems {
    /// The most items one run works on.
    pub const MAX: usize = 20;

    /// The items of a run.
    ///
    /// # Errors
    /// [`RunItemsError`] for an empty list, one too long, and one that names an item twice.
    pub fn new(items: Vec<RunItem>) -> Result<Self, RunItemsError> {
        let named: BTreeSet<ItemId> = items.iter().map(|item| item.item).collect();
        if items.is_empty() || items.len() > Self::MAX || named.len() != items.len() {
            return Err(RunItemsError);
        }
        Ok(Self(items))
    }

    /// Every item, the one the run was started for first.
    pub fn all(&self) -> &[RunItem] {
        &self.0
    }
}

impl TryFrom<Vec<RunItem>> for RunItems {
    type Error = RunItemsError;

    fn try_from(items: Vec<RunItem>) -> Result<Self, Self::Error> {
        Self::new(items)
    }
}

impl From<RunItems> for Vec<RunItem> {
    fn from(items: RunItems) -> Self {
        items.0
    }
}

/// What everybody in the project sees of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStanding {
    /// Its state.
    pub state: RunState,
    /// Whether something other than the work stopped it, and a person has it go on.
    pub held_up: bool,
    /// Which time the agent works on it: 1, and one more each time the work came back.
    pub round: u32,
    /// How its checks went when they last ran on the work as it is.
    pub checks: Option<ChecksTally>,
}

/// What a run's machine says of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunReport {
    /// Its number: a report with a higher one was made later.
    pub seq: u64,
    /// Where the run stands.
    #[serde(flatten)]
    pub standing: RunStanding,
    /// Why it stopped or waits; for the person who runs it alone.
    pub reason: Option<RunReason>,
    /// What it works on.
    pub items: RunItems,
    /// The machine it works on, for the person who runs it alone; `None` from a yw that does not
    /// name it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<RunMachine>,
    /// What it took so far, for the person who runs it alone; `None` from a yw that does not tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spending: Option<RunSpending>,
    /// What the change it published is about, for the person who runs it and, when it is shared, for
    /// every other member; `None` while nothing is published and from a yw that does not tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story: Option<PublishedStory>,
    /// The step it stands on of the pipeline it follows, for everybody in the project; `None` for a
    /// run that follows the usual order and from a yw that does not tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<PipelinePlace>,
    /// The sessions it had, for the person who runs it alone; `None` from a yw that does not tell
    /// them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sessions: Option<RunSessions>,
    /// What it was started with, for the person who runs it alone; `None` from a yw that does not tell
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub began: Option<Began>,
    /// How its open pull request differs from what it knows of it, for the person who runs it alone;
    /// `None` when nothing differs and from a yw that does not tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<PullDrift>,
}

impl RunReport {
    /// The story every member of the project may read.
    fn shared_story(&self) -> Option<&PublishedStory> {
        self.story.as_ref().filter(|story| story.shared)
    }
}

/// What becomes of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reported {
    /// It is the latest, and is kept.
    Taken {
        /// Whether it changes anything others see.
        moved: bool,
    },
    /// One at least as late is kept already.
    Known,
}

/// Whether `new` replaces `stored`, the report kept of the same run. Reports are repeated and can
/// arrive out of order; only their numbers say which is later.
pub fn decide_report(stored: Option<&RunReport>, new: &RunReport) -> Reported {
    match stored {
        Some(stored) if new.seq <= stored.seq => Reported::Known,
        Some(stored) => Reported::Taken {
            moved: stored.standing != new.standing
                || stored.items != new.items
                || stored.pipeline != new.pipeline
                || stored.shared_story() != new.shared_story(),
        },
        None => Reported::Taken { moved: true },
    }
}
