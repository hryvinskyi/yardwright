//! What a person asks of a checkout that listens beside its runs, and what the checkout answers.

use serde::{Deserialize, Serialize};

use super::{SealedText, SetupClosed, SetupDigest, SetupRefusal, StandingSetup, WantedSetup};
use crate::ids::SetupAskId;
use crate::item::SendingKey;
use crate::run::candidates::{CandidateAnswer, CandidateWant};
use crate::run::starts::{SoughtPull, Starts};
use crate::run::tree_files::{SoughtName, TreeFiles};
use crate::session::CheckoutToken;

/// What is asked of a checkout that listens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "want", rename_all = "snake_case")]
pub enum SetupWant {
    /// To be told how its runs work.
    Read,
    /// To have them work so from now on.
    Change {
        /// The name the page gave to this change, by which the machine makes it once.
        key: SendingKey,
        /// The setup the person was shown.
        seen: SetupDigest,
        /// What they want of it.
        wanted: Box<WantedSetup>,
    },
    /// Something that only the machine can open.
    Sealed {
        /// What it is.
        sealed: SealedText,
    },
    /// To be told the names of its files.
    Files {
        /// What the names are to hold; `None` for all of them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sought: Option<SoughtName>,
    },
    /// To be told what a run can begin from there.
    Starts {
        /// What the pull requests are to be found by: a part of what is written of them, or the number
        /// or the address of one, which is then told alone, open or not. `None` for all that are open.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        search: Option<SoughtPull>,
    },
    /// Something about the candidates that its machine checks.
    Candidates {
        /// What it is.
        candidates: CandidateWant,
    },
    /// To listen no more, and to end. The runs at work there go on.
    End,
}

/// One thing a member asks of a checkout of theirs that listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupAsk {
    /// Its id, never given to another ask.
    pub id: SetupAskId,
    /// The checkout.
    pub checkout: CheckoutToken,
    /// What is asked.
    pub want: SetupWant,
}

/// What the checkout answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupAnswer {
    /// Its runs work so now: as they did, or as they were asked to.
    Stands(Box<StandingSetup>),
    /// There is nothing to show or change.
    Closed(SetupClosed),
    /// Nothing was changed, and why.
    Refused(SetupRefusal),
    /// What only the browser that asked can open.
    Sealed(SealedText),
    /// It takes commands from the browser, and does nothing for what was sealed now: that does not open
    /// with its code, was answered too long ago, or is a change that the page gave up.
    NotOpened,
    /// Files of the checkout.
    Files(TreeFiles),
    /// What a run can begin from.
    Starts(Box<Starts>),
    /// What it says of its candidates.
    Candidates(Box<CandidateAnswer>),
    /// It takes nothing more to do, and ends.
    Ends,
}

impl SetupWant {
    /// Whether `answer` is one to this.
    pub fn is_answered_by(&self, answer: &SetupAnswer) -> bool {
        match answer {
            SetupAnswer::Stands(_)
            | SetupAnswer::Closed(SetupClosed::NoFile | SetupClosed::Unusable) => match self {
                Self::Read | Self::Change { .. } => true,
                Self::Sealed { .. }
                | Self::Files { .. }
                | Self::Starts { .. }
                | Self::Candidates { .. }
                | Self::End => false,
            },
            SetupAnswer::Refused(_) => match self {
                Self::Change { .. } => true,
                Self::Read
                | Self::Sealed { .. }
                | Self::Files { .. }
                | Self::Starts { .. }
                | Self::Candidates { .. }
                | Self::End => false,
            },
            SetupAnswer::Closed(SetupClosed::Commands)
            | SetupAnswer::Sealed(_)
            | SetupAnswer::NotOpened => match self {
                Self::Sealed { .. } => true,
                Self::Read
                | Self::Change { .. }
                | Self::Files { .. }
                | Self::Starts { .. }
                | Self::Candidates { .. }
                | Self::End => false,
            },
            SetupAnswer::Files(_) => match self {
                Self::Files { .. } => true,
                Self::Read
                | Self::Change { .. }
                | Self::Sealed { .. }
                | Self::Starts { .. }
                | Self::Candidates { .. }
                | Self::End => false,
            },
            SetupAnswer::Starts(_) => match self {
                Self::Starts { .. } => true,
                Self::Read
                | Self::Change { .. }
                | Self::Sealed { .. }
                | Self::Files { .. }
                | Self::Candidates { .. }
                | Self::End => false,
            },
            SetupAnswer::Candidates(answer) => match self {
                Self::Candidates { candidates } => candidates.is_answered_by(answer),
                Self::Read
                | Self::Change { .. }
                | Self::Sealed { .. }
                | Self::Files { .. }
                | Self::Starts { .. }
                | Self::End => false,
            },
            SetupAnswer::Ends => match self {
                Self::End => true,
                Self::Read
                | Self::Change { .. }
                | Self::Sealed { .. }
                | Self::Files { .. }
                | Self::Starts { .. }
                | Self::Candidates { .. } => false,
            },
        }
    }
}
