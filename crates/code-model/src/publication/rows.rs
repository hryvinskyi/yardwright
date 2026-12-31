//! What the rows of packs are, where the model has no type of its own for them.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::digest::Digest;
use crate::evidence::TestResult;
use crate::facts::LocalId;
use crate::names::{AdapterId, BuildId, Language, RelativePath};
use crate::reader::{BindingSource, BindingTarget};
use crate::snapshot::Revision;

/// A file of a snapshot, by what was read and what was concluded from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// The path.
    pub path: RelativePath,
    /// The digest of the bytes.
    pub content: Digest,
    /// The digest of the facts.
    pub facts: Digest,
    /// The language it was read as.
    pub language: Language,
    /// How many bytes it has.
    pub size: u64,
}

/// A declaration or a reference of a snapshot, named so that it is found again in another store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactsEnd {
    /// The file.
    pub path: RelativePath,
    /// The digest of the facts in which the id has its meaning.
    pub facts: Digest,
    /// The id in those facts.
    pub local: LocalId,
}

/// A file that a build or a program outside looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoveredEntry {
    /// Its path.
    pub path: RelativePath,
    /// The digest of the facts it had.
    pub facts: Digest,
}

/// A build or a program outside, whatever its version is. What it says later takes the place of what
/// it said before.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    /// A build.
    Build(BuildId),
    /// A program outside.
    Adapter(AdapterId),
}

impl Speaker {
    /// Whose word something is.
    pub fn of(source: &BindingSource) -> Self {
        match source {
            BindingSource::Build { build, .. } => Self::Build(build.clone()),
            BindingSource::Adapter { program, .. } => Self::Adapter(program.id().clone()),
        }
    }
}

/// The name by which those who spoke of a snapshot are in one order everywhere.
impl fmt::Display for Speaker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Build(build) => write!(f, "build:{build}"),
            Self::Adapter(id) => write!(f, "adapter:{id}"),
        }
    }
}

/// A build or a program outside, with files that it looked at. One that looked at many has several
/// rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WitnessRow {
    /// Who it is.
    pub source: BindingSource,
    /// The revision it saw.
    pub revision: Revision,
    /// The files, with or without a binding in them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<CoveredEntry>,
}

/// The word of a build or of a program outside where a reference leads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingRow {
    /// The reference.
    pub reference: FactsEnd,
    /// What it leads to.
    pub target: BindingTarget<FactsEnd>,
    /// Whose word it is.
    pub source: BindingSource,
    /// The revision it was said of.
    pub revision: Revision,
}

/// A run of a declaration that a report of coverage saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservationRow {
    /// The declaration.
    pub target: FactsEnd,
    /// The digest of the report.
    pub report: Digest,
    /// The test; none when the report does not tell its tests apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<String>,
    /// How the test ended.
    pub result: TestResult,
    /// The revision the test ran on.
    pub revision: Revision,
}
