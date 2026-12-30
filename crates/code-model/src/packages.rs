//! Packages as their manifests and lock files state them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::names::{Directory, Ecosystem, RelativePath};
use crate::place::Site;

/// A package that the repository holds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Package {
    /// The name in its ecosystem.
    pub name: String,
    /// The version its manifest states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The ecosystem.
    pub ecosystem: Ecosystem,
    /// The directory it fills.
    pub directory: Directory,
    /// The manifest that declares it.
    pub manifest: RelativePath,
    /// Where its code stands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roots: Vec<SourceRoot>,
    /// What it is built from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<Dependency>,
    /// The parts that a build can switch on, each with what it switches on besides, as the manifest
    /// writes it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub features: BTreeMap<String, Vec<String>>,
}

/// A directory from which the modules of a package are counted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceRoot {
    /// The directory.
    pub directory: Directory,
    /// The segments that stand before the path of a module below the directory: a namespace, or the
    /// name that other packages import the code by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prefix: Vec<String>,
    /// Whether each file directly in the directory is a program or a library of its own, so that
    /// none of them sees the modules of another. With [`ReachedNames::Itself`] the root is one such file, and
    /// its directory is the module of that file.
    #[serde(default)]
    pub each_file_alone: bool,
    /// Whether the code is there for tests only.
    #[serde(default)]
    pub test: bool,
    /// Which names lead to it, and for whom.
    #[serde(default, skip_serializing_if = "Reach::is_default")]
    pub reach: Reach,
}

/// Which names that begin with the prefix of a root lead to it, and for whom.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Reach {
    /// The names that the root speaks of.
    #[serde(default)]
    pub names: ReachedNames,
    /// Whether only the files of the package itself name it so, as they do by an alias that their
    /// configuration gives.
    #[serde(default)]
    pub own_only: bool,
}

/// The names that a root speaks of. Of several roots the one with the longest prefix that speaks of
/// a name says where it leads.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ReachedNames {
    /// The prefix and all names behind it.
    #[default]
    Everything,
    /// The prefix alone. The root is then a module.
    Itself,
    /// All names behind the prefix, and not the prefix.
    Inside,
    /// The prefix and all names behind it, which lead nowhere: the package does not offer them.
    Nothing,
}

impl Reach {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A package that another one is built from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Dependency {
    /// The name in the ecosystem.
    pub name: String,
    /// How the modules begin by which code names it, each as its segments, when that is not simply
    /// its name: another name given in the manifest, a spelling that the language asks for, the
    /// namespaces it declares. Empty when code names it by its name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imported_as: Vec<Vec<String>>,
    /// The versions the manifest admits, as it writes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
    /// The versions the lock file holds. There can be several of one name, and none without a lock
    /// file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<String>,
    /// The directory of the package when it stands in the repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<Directory>,
    /// Whether only tests, examples or tools of development need it.
    #[serde(default)]
    pub development: bool,
    /// Where the manifest names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<Site>,
    /// The manifest that names it, which for an inherited dependency is not that of the package.
    pub manifest: RelativePath,
}
