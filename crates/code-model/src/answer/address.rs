//! Definitions as an answer names them.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::digest::Digest;
use crate::facts::{Condition, DeclarationKind, FileModule};
use crate::names::{RelativePath, RepositoryId};
use crate::place::{Site, Span};

/// How many digits of the file's digest a key holds.
const KEY_DIGITS: usize = 12;

/// Where a definition stands, in words that hold outside the graph that answered.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Address {
    /// The repository.
    pub repository: RepositoryId,
    /// The file.
    pub path: RelativePath,
    /// The module or the namespace of the file.
    pub module: FileModule,
    /// The modules inside the file, the containers and the name, joined by `::` in every language.
    /// A member of an implementation of a trait is `<Type as Trait>::name`, and one of a type's own
    /// implementation `Type::name`.
    pub qualified: String,
    /// Where the name stands.
    pub site: Site,
    /// All of the definition.
    pub extent: Span,
    /// The digest of the file's bytes, by which a text is known to be the one that is meant.
    pub digest: Digest,
}

impl Address {
    /// The text that stands for this address in the rest of the answer.
    pub fn key(&self) -> NodeKey {
        let digits: String = self.digest.to_string().chars().take(KEY_DIGITS).collect();
        NodeKey(format!(
            "{}:{}#{}@{}~{digits}",
            self.repository, self.path, self.qualified, self.site.span.start
        ))
    }
}

/// A short text that stands for one definition inside one answer: the repository, the file, the
/// qualified name, the offset of the name and the beginning of the file's digest. The same
/// definition in a file that did not change has the same key in every answer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NodeKey(String);

impl NodeKey {
    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NodeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A definition with what is told of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// What the links and the other parts of the answer call it: the key of its address.
    pub key: NodeKey,
    /// Where it stands.
    pub address: Address,
    /// What it is.
    pub kind: DeclarationKind,
    /// Whether it is there for tests only.
    #[serde(default)]
    pub test: bool,
    /// The conditions of compilation it stands under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// The digest of what those who use it depend on.
    pub signature: Digest,
    /// The digest of the rest of it.
    pub body: Digest,
    /// The name of the package it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}
