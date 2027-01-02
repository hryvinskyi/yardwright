//! What the code says now about one address, held against what was proven before.

use serde::{Deserialize, Serialize};

use super::address::CodeProof;
use crate::document::ContentDigest;

/// Where a statement stands, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementState {
    /// The code is what it was when somebody checked the statement.
    Held,
    /// Nobody checked it as it is written.
    Unconfirmed,
    /// Nothing sure can be said.
    Uncertain,
    /// The code is another one.
    Changed,
    /// Something that it names is not there.
    Broken,
}

/// Why something that a statement names is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoneReason {
    NoFile,
    NoSymbol,
    /// It is written with other upper and lower case.
    LetterCase,
}

/// What of the code is another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeReason {
    /// What the level looks at.
    OtherCode,
    /// One function does not call the other any more.
    NoCall,
}

/// Why nothing sure can be said of an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoubtReason {
    /// Several places are called so.
    Ambiguous,
    /// The code graph leaves such files out.
    NotInGraph,
    /// Not all of the file was read.
    Unread,
    /// Something on the way to it is not known.
    Unproven,
    /// The time was over before the answer.
    NotFinished,
    /// No graph of the branch is published.
    NoGraph,
    /// The proof was made by other rules, and the file is another one.
    RulesChanged,
    /// Only a clone has the text that was proven, and the file is another one.
    SeenOnAMachineOnly,
    /// The clone does not have the commit of the check.
    CommitNotHere,
    /// Only a branch that is not merged has it.
    OnlyInBranch,
    /// It cannot be looked at so closely.
    NoSuchLevel,
}

/// What the code says now about an address, on the level that somebody asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeNow {
    There(CodeProof),
    /// The file is there with this digest, and what it says is not known here.
    FileOnly(ContentDigest),
    NoCall,
    Gone(GoneReason),
    Unknown(DoubtReason),
}

/// What follows for one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
pub enum AddressVerdict {
    Held,
    Uncertain(DoubtReason),
    Changed(ChangeReason),
    Broken(GoneReason),
}

impl AddressVerdict {
    pub const fn state(self) -> StatementState {
        match self {
            Self::Held => StatementState::Held,
            Self::Uncertain(_) => StatementState::Uncertain,
            Self::Changed(_) => StatementState::Changed,
            Self::Broken(_) => StatementState::Broken,
        }
    }
}

impl CodeProof {
    /// What follows from the code as it is now for somebody who relies on this proof.
    pub fn against(&self, now: &CodeNow) -> AddressVerdict {
        match now {
            CodeNow::There(now) => self.against_proof(now),
            CodeNow::FileOnly(digest) if self.files.as_ref() == Some(digest) => {
                AddressVerdict::Held
            }
            CodeNow::FileOnly(_) => AddressVerdict::Uncertain(DoubtReason::SeenOnAMachineOnly),
            CodeNow::NoCall => AddressVerdict::Changed(ChangeReason::NoCall),
            CodeNow::Gone(reason) => AddressVerdict::Broken(*reason),
            CodeNow::Unknown(reason) => AddressVerdict::Uncertain(*reason),
        }
    }

    fn against_proof(&self, now: &Self) -> AddressVerdict {
        if self.level != now.level {
            return AddressVerdict::Uncertain(DoubtReason::NoSuchLevel);
        }
        if self.files.is_some() && self.files == now.files {
            return AddressVerdict::Held;
        }
        if self.rules != now.rules {
            return AddressVerdict::Uncertain(DoubtReason::RulesChanged);
        }
        if self.digest == now.digest {
            AddressVerdict::Held
        } else {
            AddressVerdict::Changed(ChangeReason::OtherCode)
        }
    }
}

#[cfg(test)]
#[path = "verdict_tests.rs"]
mod tests;
