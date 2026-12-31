//! What a machine offers a person to begin a run from: the open pull requests of its repository, the
//! branches there are to go into, and the runs whose work is there.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::bounded::at_most;
use super::foreign_line::ForeignLine;
use super::{RunKey, RunReason};
use crate::commit::{CommitSha, read_full};
use crate::ids::ItemId;
use crate::member::ExternalLogin;
use crate::radar::BranchName;
use crate::review::PrRef;
use crate::text::{has_control, string_value};

/// What a run can begin from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Starts {
    /// The pull requests that were sought.
    pub pulls: OfferedPulls,
    /// The branches a run can go into, whatever was sought: [`Self::MAX_BRANCHES`] at most.
    #[serde(deserialize_with = "at_most::<{ Starts::MAX_BRANCHES }, _, _>")]
    pub branches: Vec<BranchName>,
    /// Whether these are all of them.
    pub all_branches: bool,
    /// The runs whose work another can begin from, the last started first, whatever was sought:
    /// [`Self::MAX_RUNS`] at most.
    #[serde(deserialize_with = "at_most::<{ Starts::MAX_RUNS }, _, _>")]
    pub runs: Vec<OfferedRun>,
    /// Whether these are all of them.
    pub all_runs: bool,
}

impl Starts {
    /// The most pull requests that are offered at once.
    pub const MAX_PULLS: usize = 50;

    /// The most branches.
    pub const MAX_BRANCHES: usize = 1000;

    /// The most runs.
    pub const MAX_RUNS: usize = 50;
}

/// The pull requests of a repository that a person picks from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferedPulls {
    /// The forge told them.
    Listed {
        /// The last changed first, [`Starts::MAX_PULLS`] at most. When the number, the name or
        /// the address of one was sought, that one alone, also when it is no longer open.
        #[serde(deserialize_with = "at_most::<{ Starts::MAX_PULLS }, _, _>")]
        pulls: Vec<OfferedPull>,
        /// What is open beside them.
        rest: PullsRest,
    },
    /// They were not read, or there is none by the name that was sought.
    Unread {
        /// Why.
        why: RunReason,
    },
}

/// What is open beside the pull requests of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullsRest {
    /// None that was sought.
    Nothing,
    /// At least one more that was sought.
    More,
    /// Some that nobody looked at, so whether any of them was sought is not known.
    NotLookedAt,
}

/// A pull request to begin from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedPull {
    /// The pull request.
    pub pr: PrRef,
    /// Its title.
    pub title: ForeignLine,
    /// Who opened it; `None` once their account is deleted.
    pub author: Option<ExternalLogin>,
    /// Its branch.
    pub branch: ForeignLine,
    /// The branch it goes into.
    pub base: ForeignLine,
    /// The commit it shows, by its full name.
    #[serde(deserialize_with = "read_full")]
    pub head: CommitSha,
    /// Whether the person who is signed in on the machine opened it.
    pub is_own: bool,
    /// Whether it is a draft.
    pub is_draft: bool,
    /// Whether its branch is in a fork.
    pub is_fork: bool,
    /// Why no run begins from it, whatever the person agrees to; `None` when one can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<RunReason>,
}

/// A run whose work another can begin from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedRun {
    /// The run.
    pub run: RunKey,
    /// The item it was started for.
    pub item: ItemId,
    /// The branch its work is on.
    pub branch: BranchName,
    /// Its open pull request: another run begins from what that shows, and goes into its branch. `None`
    /// for a run that is over and has none: another begins from the last commit of its branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<PrRef>,
}

/// What a person typed to find a pull request by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SoughtPull(String);

/// Why a text is nothing to look for a pull request by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a pull request is looked for by 1 to 200 characters on one line")]
pub struct SoughtPullError;

impl SoughtPull {
    /// The longest text, in characters.
    pub const MAX_CHARS: usize = 200;

    /// Parses a text, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`SoughtPullError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, SoughtPullError> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > Self::MAX_CHARS || has_control(text) {
            Err(SoughtPullError)
        } else {
            Ok(Self(text.to_owned()))
        }
    }
}

string_value!(SoughtPull, SoughtPullError);
