//! What a process that was begun from the browser is to do, as it is written down for it, and what it says of
//! how that went. Both lie in a directory of their own, by the key that it was asked for under.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_candidate::ChangeName;
use yw_domain::item::SendingKey;
use yw_domain::proposal::CandidateDigest;
use yw_domain::run::candidates::{ProcessKind, ProcessState, Said};

use super::super::journal::Journals;
use crate::commands::work_dir::WorkDir;

/// The shape in which this yw writes down what is to be done.
const VERSION: u32 = 1;

/// The directory of one such process.
pub(super) type AskedDir = WorkDir<Kept, Word>;

impl AskedDir {
    /// The directory of what is asked for under `key`, whether it exists or not.
    pub(super) fn of(journals: &Journals, key: &SendingKey) -> Self {
        Self::at(journals.asked().join(key.as_str()))
    }
}

/// What is written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    version: u32,
    /// What it was asked for under.
    pub(super) key: SendingKey,
    /// When its process was begun.
    #[serde(with = "time::serde::rfc3339")]
    pub(super) began_at: OffsetDateTime,
    /// What is to be done.
    #[serde(flatten)]
    pub(super) work: Work,
}

impl Kept {
    /// That `work` is begun now under `key`.
    pub(super) fn now(key: SendingKey, work: Work) -> Self {
        Self {
            version: VERSION,
            key,
            began_at: OffsetDateTime::now_utc(),
            work,
        }
    }

    /// Whether this yw knows all that it says.
    pub(super) const fn is_known(&self) -> bool {
        self.version <= VERSION
    }
}

/// What is to be done, by a command of a person's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Work {
    /// Join changes and check them.
    Check {
        /// The scenario.
        scenario: String,
        /// The changes; none for those that the project's command lists.
        changes: Vec<ChangeName>,
    },
    /// Check a candidate once more.
    Again {
        /// The scenario.
        scenario: String,
        /// The changes; none for those that the project's command lists.
        changes: Vec<ChangeName>,
        /// Those of them that are left out.
        without: Vec<ChangeName>,
        /// Whether the trials that ended are not made again.
        goes_on: bool,
        /// The candidate; none for another one than was checked before.
        candidate: Option<CandidateDigest>,
    },
}

impl Work {
    /// What a page is told that it is.
    pub(super) const fn kind(&self) -> ProcessKind {
        match self {
            Self::Check { .. } => ProcessKind::Check,
            Self::Again { .. } => ProcessKind::Again,
        }
    }

    /// The candidate, where it is known before anything is done.
    pub(super) const fn candidate(&self) -> Option<&CandidateDigest> {
        match self {
            Self::Check { .. } => None,
            Self::Again { candidate, .. } => candidate.as_ref(),
        }
    }

    /// The scenario.
    pub(super) fn scenario(&self) -> &str {
        match self {
            Self::Check { scenario, .. } | Self::Again { scenario, .. } => scenario,
        }
    }

    /// What yw is given to do it.
    pub(super) fn arguments(&self) -> Vec<String> {
        match self {
            Self::Check { scenario, changes } => check(scenario, changes, &[], false),
            Self::Again {
                scenario,
                changes,
                without,
                goes_on,
                candidate: _,
            } => check(scenario, changes, without, *goes_on),
        }
    }
}

/// The arguments of a check. Each value stands behind the name of its option, so that none is taken for one.
fn check(
    scenario: &str,
    changes: &[ChangeName],
    without: &[ChangeName],
    goes_on: bool,
) -> Vec<String> {
    let mut arguments: Vec<String> = ["candidate", "check", scenario].map(str::to_owned).into();
    let changes = changes.iter().map(|change| format!("--change={change}"));
    let without = without.iter().map(|change| format!("--without={change}"));
    arguments.extend(changes.chain(without));
    arguments.extend(goes_on.then(|| "--continue".to_owned()));
    arguments
}

/// What the process says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Word {
    /// The candidate, once its changes are put together.
    #[serde(default)]
    pub(super) candidate: Option<CandidateDigest>,
    /// How it ended, once it did.
    #[serde(default)]
    pub(super) end: Option<End>,
}

/// How a process ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum End {
    /// It did what it was begun for.
    Done,
    /// It did not.
    Refused(Said),
    /// Nobody can say whether it did.
    Unsure(Said),
}

impl From<End> for ProcessState {
    fn from(end: End) -> Self {
        match end {
            End::Done => Self::Done,
            End::Refused(said) => Self::Refused(said),
            End::Unsure(said) => Self::Unsure { said: Some(said) },
        }
    }
}
