//! Which code a graph is of, and what makes two graphs the same one.

mod identity;
#[cfg(test)]
mod identity_tests;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::digest::{Digest, Digester};
use crate::facts::{FactsVersion, GrammarVersion};
use crate::names::{AdapterId, BuildId, Language, RepositoryId};
use crate::text::validated_text;

/// Whose graph it is. Nothing on one shelf is ever found from another.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Shelf {
    /// The project, by a text that only the caller understands.
    pub project: String,
    /// The repository in the project.
    pub repository: RepositoryId,
}

/// A commit by its full object name: 40 or 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Revision(String);

/// Why a text is not a revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RevisionError {
    /// The text is not a full object name.
    #[error("a revision is the full name of a commit: 40 or 64 lowercase hexadecimal digits")]
    Malformed,
}

impl Revision {
    /// Parses the full name of a commit.
    ///
    /// # Errors
    /// [`RevisionError::Malformed`] for anything else, a shortened name among it.
    pub fn parse(value: &str) -> Result<Self, RevisionError> {
        let digit = |byte: u8| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f');
        if !matches!(value.len(), 40 | 64) || !value.bytes().all(digit) {
            return Err(RevisionError::Malformed);
        }
        Ok(Self(value.to_owned()))
    }

    /// The name that Git gives to no commit.
    #[cfg(any(test, feature = "fakes"))]
    pub(crate) fn zero() -> Self {
        Self("0".repeat(40))
    }
}

validated_text!(Revision, RevisionError);

/// Which files of a repository a graph was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Layer {
    /// Those of the revision, as they were published.
    Published {
        /// The number of the publication among those of its target.
        generation: u64,
    },
    /// Those of the revision.
    Revision,
    /// Those of the staging area over the revision.
    Staged,
    /// Those of the working tree over the revision.
    Working,
    /// A layer this version does not know. It may differ from the revision.
    #[serde(other)]
    Other,
}

impl Layer {
    /// Whether it holds files that no commit has, for all that is known.
    pub const fn is_local(self) -> bool {
        match self {
            Self::Published { .. } | Self::Revision => false,
            Self::Staged | Self::Working | Self::Other => true,
        }
    }
}

/// The version of the rules by which files are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SelectionVersion(pub u32);

/// The version of the rules by which names and types are resolved across files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ResolverVersion(pub u32);

impl ResolverVersion {
    /// The present version. It is raised whenever the same facts would be answered otherwise.
    pub const CURRENT: Self = Self(2);
}

/// Everything that a snapshot depends on. Two snapshots of equal inputs answer alike.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotInputs {
    /// The repository.
    pub repository: RepositoryId,
    /// The revision.
    pub revision: Revision,
    /// The build whose view of the code it is; none when it is of no build in particular.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildId>,
    /// The rules by which the files were chosen.
    pub selection: SelectionVersion,
    /// The rules by which the facts were made.
    pub facts: FactsVersion,
    /// The grammars the files were read by.
    #[serde(default)]
    pub grammars: BTreeMap<Language, GrammarVersion>,
    /// The artifacts of builds that bound names, by the digest of each.
    #[serde(default)]
    pub artifacts: BTreeMap<BuildId, Digest>,
    /// The programs outside that gave facts or bindings, by the version of each.
    #[serde(default)]
    pub adapters: BTreeMap<AdapterId, String>,
    /// The rules by which names and types are resolved.
    pub resolver: ResolverVersion,
    /// The digest of the list of files, with the digest of each one's facts.
    pub files: Digest,
    /// The digest of the packages.
    pub packages: Digest,
    /// The digest of the interfaces.
    pub interfaces: Digest,
    /// The digest of what builds, programs outside and reports said of these files, and of what is not
    /// known and stands in the facts of no file.
    #[serde(default = "nothing_said")]
    pub evidence: Digest,
}

/// The digest of the evidence where nobody said anything.
fn nothing_said() -> Digest {
    Digester::new().finish()
}

/// The state of the code that an answer is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// The repository.
    pub repository: RepositoryId,
    /// The revision. Under a staged or a working layer it is the one the changes lie on.
    pub revision: Revision,
    /// Which files over that revision.
    pub layer: Layer,
    /// The identity of the snapshot.
    pub snapshot: Digest,
    /// When the snapshot was made, in RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built_at: Option<String>,
}
