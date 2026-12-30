//! What is sent when a snapshot is published, and how a publication moves on.

mod pack;
#[cfg(test)]
mod pack_tests;
mod parts;
#[cfg(test)]
mod parts_tests;
mod state;
#[cfg(test)]
mod state_tests;

pub use pack::{
    BindingRow, FactsEnd, FileEntry, MOST_PACK_BYTES, MOST_SENT_BYTES, ObservationRow, Pack,
    PackError, PackKind, PackRows, PackSummary,
};
pub use parts::{FactsPart, JoinRefused, MOST_PART_BYTES, TextPart};
pub use state::{PublicationState, Refusal, StateRefused};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::names::Language;
use crate::reader::{Coverage, CoverageLevel};
use crate::snapshot::{Revision, SnapshotInputs};

/// What a snapshot is published as.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// The state of a branch.
    Branch(String),
    /// The revision at which a branch left its base. It is kept to tell what that branch changes, and
    /// for nothing else.
    BaseOf(String),
}

/// Where a target stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pointer {
    /// The generation it names.
    pub generation: u64,
    /// How often the pointer has moved, going back included. A pointer that went away and came back
    /// is told by this from one that never moved.
    pub moved: u64,
    /// The revision of the generation.
    pub revision: Revision,
}

/// What a publisher says before anything is sent. It stays small however large the repository is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPublication {
    /// What the snapshot is published as.
    pub target: Target,
    /// The revision it is of.
    pub revision: Revision,
    /// Where the revision left the default branch, as the publisher's Git says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Revision>,
    /// Where the target stood when the publisher looked; none when it had nothing yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<Pointer>,
    /// Whether somebody said that this revision is to replace the published one although it does
    /// not come after it.
    #[serde(default)]
    pub out_of_order: bool,
    /// Everything the snapshot depends on.
    pub inputs: SnapshotInputs,
    /// What the snapshot has to cover to be published.
    #[serde(default)]
    pub requirements: Requirements,
    /// What will be sent of each kind, but for the kinds that are asked for by digest
    /// ([`PackKind::is_asked_for`]): what of those is sent depends on what is there already.
    pub packs: BTreeMap<PackKind, PackSummary>,
    /// Whether the texts of the files are sent too.
    #[serde(default)]
    pub texts: bool,
}

/// How well the files of each language have to be covered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirements {
    /// The lowest level that every file of the language has to reach.
    #[serde(default)]
    pub languages: BTreeMap<Language, CoverageLevel>,
}

impl Requirements {
    /// The languages that fall short, each with the number of files that do. A language without a
    /// file falls short of nothing.
    pub fn unmet(&self, coverage: &Coverage) -> BTreeMap<Language, u64> {
        self.languages
            .iter()
            .filter_map(|(language, level)| {
                let files = coverage.languages.get(language)?;
                let short = match level {
                    CoverageLevel::Syntax => 0,
                    CoverageLevel::Declared => files.syntax,
                    CoverageLevel::Semantic => files.syntax.saturating_add(files.declared),
                };
                (short > 0).then(|| (language.clone(), short))
            })
            .collect()
    }
}
