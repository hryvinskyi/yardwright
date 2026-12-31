//! The answer to "what does this change reach".

use serde::{Deserialize, Serialize};

use super::{Address, Fragment, Implementation, Link, Node, RelatedTest};
use crate::names::{Ecosystem, RelativePath};
use crate::snapshot::Version;

/// What changed between two states of the code, and who depends on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Impact {
    /// The state before the change.
    pub before: Version,
    /// The state after it.
    pub after: Version,
    /// What changed.
    pub changes: Vec<Change>,
    /// Every definition that a part of this answer names, of either state.
    pub nodes: Vec<Node>,
    /// Who depends on what changed, those whose use is broken first.
    pub consumers: Vec<Consumer>,
    /// What may run where a changed contract is called.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implementations: Vec<Implementation>,
    /// The tests that have to do with what changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<RelatedTest>,
    /// The texts of definitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fragments: Vec<Fragment>,
}

/// One of the two states that are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewSide {
    /// The state before the change.
    Before,
    /// The state after it. A side this version does not know is read as this one.
    #[serde(other)]
    After,
}

/// A step from what changed towards who depends on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consumer {
    /// The state that the link and its places are of.
    pub side: ViewSide,
    /// Whether the use led to a definition before the change and leads to nothing after it.
    #[serde(default)]
    pub broken: bool,
    /// The use.
    pub link: Link,
}

/// What a change is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// A definition is new.
    Added,
    /// A definition is gone.
    Removed,
    /// What the users of a definition depend on changed.
    Signature,
    /// Only the inside of a definition changed.
    Body,
    /// A definition has another name, and may stand elsewhere too.
    Renamed,
    /// A definition stands elsewhere under the same name.
    Moved,
    /// A package is needed in another version, is new or is gone.
    Dependency,
    /// Something changed that decides how names are resolved, or a document of an interface did.
    Configuration,
    /// The code is the same and what is known of it changed.
    Evidence,
    /// A kind of change this version does not know.
    #[serde(other)]
    Other,
}

impl ChangeKind {
    /// The change as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Signature => "signature changed",
            Self::Body => "body changed",
            Self::Renamed => "renamed",
            Self::Moved => "moved",
            Self::Dependency => "dependency changed",
            Self::Configuration => "configuration changed",
            Self::Evidence => "evidence changed",
            Self::Other => "changed",
        }
    }
}

/// Why a definition that is gone and one that is new are taken for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairGround {
    /// Their bodies are equal.
    SameBody,
    /// Their signatures are equal.
    SameSignature,
    /// The file was renamed.
    FileRenamed,
    /// A ground this version does not know.
    #[serde(other)]
    Other,
}

impl PairGround {
    /// The ground as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::SameBody => "the body is the same",
            Self::SameSignature => "the signature is the same",
            Self::FileRenamed => "the file was renamed",
            Self::Other => "a ground this version has no words for",
        }
    }
}

/// One thing that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// What the change is.
    pub kind: ChangeKind,
    /// The definition before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Address>,
    /// The definition after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Address>,
    /// Why the two are taken for one, when the name or the file differs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grounds: Vec<PairGround>,
    /// The definitions that fit equally well as the other side of a rename, so that none was
    /// taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partners: Vec<Address>,
    /// The package, for a change of a dependency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency: Option<DependencyChange>,
    /// The file that changed, when the change is of no definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<RelativePath>,
    /// What else can be said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// A package that is needed otherwise than before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyChange {
    /// The ecosystem of the package.
    pub ecosystem: Ecosystem,
    /// The name of the package.
    pub package: String,
    /// The versions before the change: the locked ones, or the requirement where none is locked or
    /// the same ones are locked before and after.
    /// None when the package was not needed, and an empty list when it was needed and no version is
    /// stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Vec<String>>,
    /// The versions after it, by the same rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Vec<String>>,
}
