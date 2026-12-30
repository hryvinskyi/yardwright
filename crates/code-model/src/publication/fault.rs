//! What keeps a snapshot from being published.

use serde::{Deserialize, Serialize};

use super::{FactsEnd, PackKind, Refusal};
use crate::digest::Digest;
use crate::names::{Language, RelativePath};
use crate::reader::BindingSource;

/// How many faults are told. The number of all is told beside them.
pub const MOST_TOLD: usize = 20;

/// One thing that is missing from a snapshot or does not hold in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fault", rename_all = "snake_case")]
pub enum Fault {
    /// A pack did not arrive.
    Pack {
        /// What its rows are.
        kind: PackKind,
        /// Where it stands among the packs of its kind.
        place: u32,
    },
    /// The packs of a kind are others than were announced.
    Packs {
        /// The kind.
        kind: PackKind,
    },
    /// The facts of a file did not arrive.
    Facts {
        /// The file.
        path: RelativePath,
        /// Their digest.
        facts: Digest,
    },
    /// The text of a file did not arrive.
    Text {
        /// The file.
        path: RelativePath,
        /// Its digest.
        content: Digest,
    },
    /// A pack of files begins with one that does not stand behind the last one of the pack before.
    Order {
        /// The file.
        path: RelativePath,
    },
    /// The facts of a file are of another language or were read by another grammar than is said.
    Rules {
        /// The file.
        path: RelativePath,
    },
    /// A build or a program outside covers a file that the snapshot does not have with these facts.
    Covered {
        /// The file.
        path: RelativePath,
    },
    /// A binding begins at a reference that is not there.
    Reference {
        /// The reference.
        end: FactsEnd,
    },
    /// A binding or an observation is of a declaration that is not there.
    Declaration {
        /// The declaration.
        end: FactsEnd,
    },
    /// A binding is the word of somebody who is not named, or is named otherwise elsewhere.
    Witness {
        /// Whose word it is.
        source: BindingSource,
    },
    /// A report is said to be of two revisions.
    Report {
        /// The digest of the report.
        report: Digest,
    },
    /// The snapshot rests on something else than was announced.
    Inputs,
    /// Files are not covered as well as was required.
    Coverage {
        /// Their language.
        language: Language,
        /// How many they are.
        files: u64,
    },
}

impl Fault {
    /// Why a snapshot with this fault is turned down.
    pub const fn refusal(&self) -> Refusal {
        match self {
            Self::Pack { .. }
            | Self::Facts { .. }
            | Self::Text { .. }
            | Self::Covered { .. }
            | Self::Reference { .. }
            | Self::Declaration { .. } => Refusal::Incomplete,
            Self::Packs { .. }
            | Self::Order { .. }
            | Self::Rules { .. }
            | Self::Witness { .. }
            | Self::Report { .. }
            | Self::Inputs => Refusal::Damaged,
            Self::Coverage { .. } => Refusal::Coverage,
        }
    }
}

/// The faults of a snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Faults {
    /// The first [`MOST_TOLD`] of them.
    pub first: Vec<Fault>,
    /// How many there are.
    pub count: u64,
}

impl Faults {
    /// Counts one more.
    pub fn add(&mut self, fault: Fault) {
        if self.first.len() < MOST_TOLD {
            self.first.push(fault);
        }
        self.count = self.count.saturating_add(1);
    }

    /// Counts those that were found later too.
    pub fn append(&mut self, later: Self) {
        let room = MOST_TOLD.saturating_sub(self.first.len());
        self.first.extend(later.first.into_iter().take(room));
        self.count = self.count.saturating_add(later.count);
    }

    /// Why the snapshot is turned down, which the first fault says; none when there is no fault.
    pub fn refusal(&self) -> Option<Refusal> {
        self.first.first().map(Fault::refusal)
    }
}
