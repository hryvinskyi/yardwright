//! Where a reference leads, and what that was learned from.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{ReferenceId, SymbolId};
use crate::digest::{Digest, Digester};
use crate::evidence::{Confidence, Evidence};
use crate::facts::{FileModule, ModuleRef};
use crate::gaps::Gap;
use crate::names::{Ecosystem, RelativePath};

/// Where a reference leads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    /// The reference.
    pub reference: ReferenceId,
    /// The declarations it leads to. Several are possible ones, of which one or more hold.
    pub targets: Vec<ResolvedTarget>,
    /// What it leads to in packages whose code is not in the repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside: Vec<OutsideTarget>,
    /// What was not known on the way. A target outside that only the text names has a gap too, since
    /// its code was not read; for one that a build names there is none.
    pub gaps: Vec<Gap>,
    /// What the resolution rests on. It holds until one of these changes.
    pub used: BTreeSet<Used>,
}

/// A declaration that a reference leads to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedTarget {
    /// The declaration.
    pub symbol: SymbolId,
    /// How sure it is.
    pub confidence: Confidence,
    /// What says so.
    pub evidence: Vec<Evidence>,
}

/// A declaration that a reference leads to in a package whose code is not in the repository.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OutsideTarget {
    /// The ecosystem of the package.
    pub ecosystem: Ecosystem,
    /// The name of the package.
    pub package: String,
    /// The module that the name is looked for in, as the file of the reference states it; none when
    /// nothing states one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<ModuleRef>,
    /// The name of the declaration.
    pub name: String,
    /// The versions of the package that the lock file holds, or that builds say they read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<String>,
}

/// One thing that a resolution asked for, whether or not there was anything.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Used {
    /// The declarations, the imports or the implementations of a name, and what may hold the class of
    /// that name.
    Name(String),
    /// The files of a module: what it holds, what it passes on, whether it is there at all.
    Module(ModuleDigest),
    /// The facts of one file.
    File(RelativePath),
    /// The declarations that stand under a name.
    Subtypes(String),
    /// The packages and their dependencies.
    Packages,
    /// The bindings of the references of one file.
    Bindings(RelativePath),
    /// The members of one declaration.
    Members(SymbolAddressDigest),
}

/// A module by its digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModuleDigest(Digest);

impl ModuleDigest {
    /// The digest of a module.
    pub fn of(module: &FileModule) -> Self {
        let mut digester = Digester::new();
        let segments = match module {
            FileModule::Tree(segments) => {
                digester.part(b"tree");
                segments
            }
            FileModule::Named(segments) => {
                digester.part(b"named");
                segments
            }
        };
        for segment in segments {
            digester.part(segment.as_bytes());
        }
        Self(digester.finish())
    }
}

/// A declaration by the digest of its file and its qualified name. Two of one name in one file share
/// it, and so does the same declaration after a change of its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SymbolAddressDigest(Digest);

impl SymbolAddressDigest {
    /// The digest of the declaration of this qualified name in this file.
    pub fn of(path: &RelativePath, qualified: &str) -> Self {
        let mut digester = Digester::new();
        digester.part(path.as_str().as_bytes());
        digester.part(qualified.as_bytes());
        Self(digester.finish())
    }
}
