//! Modules, and the names that are looked for in them.

use serde::{Deserialize, Serialize};

use super::Condition;

/// The module a file is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileModule {
    /// The path from the root of the repository, without the extension and without the stem that
    /// an entry file has in its language (`mod`, `lib`, `main`, `index`, `__init__`).
    Tree(Vec<String>),
    /// A namespace that the text declares, whatever the path of the file.
    Named(Vec<String>),
}

/// The module that a name is looked for in, as far as one file can tell.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleRef {
    /// Counted from the root of the repository. A relative import is settled to this.
    Tree(Vec<String>),
    /// Counted from the source root that holds the file.
    Root(Vec<String>),
    /// Counted from the source roots of the file's package, and where none of them has it from the
    /// dependency that the first segment names.
    Absolute(Vec<String>),
    /// A namespace.
    Named(Vec<String>),
    /// A module of a package that is named outright.
    Package {
        /// The name of the package.
        name: String,
        /// The path of the module inside it.
        path: Vec<String>,
    },
}

/// By which rule of its language a name may lead to a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameGround {
    /// The file declares it.
    SameFile,
    /// The file imports it by name.
    Import,
    /// Another file of the same module declares it.
    SameModule,
    /// The file imports everything of the module.
    Glob,
    /// The language brings it into every file.
    Ambient,
}

impl NameGround {
    /// Whether the text or the module itself says where the name leads, so that nothing else can
    /// hold it.
    pub const fn is_explicit(self) -> bool {
        match self {
            Self::SameFile | Self::Import | Self::SameModule => true,
            Self::Glob | Self::Ambient => false,
        }
    }
}

/// One declaration that a name may lead to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Candidate {
    /// The module it is looked for in.
    pub module: ModuleRef,
    /// Its name there, which is not that of an alias.
    pub name: String,
    /// The rule that leads to it.
    pub ground: NameGround,
    /// Its precedence in the language, the lowest first. Of the ranks at which anything exists only
    /// the lowest counts, and candidates of one rank stand beside each other.
    pub rank: u8,
    /// The conditions of compilation under which the name leads there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
}

/// A name with every place it may lead to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NamePath {
    /// Where it may lead. None when it leads out of what the graph can hold, as a type parameter
    /// does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Candidate>,
    /// The name as the text writes it.
    pub written: String,
}

impl NamePath {
    /// What the candidates begin with: the first segment of the module, or the name of the package.
    /// Where the module has no segment the name itself is the first one, as when a whole package is
    /// imported. A path from the root of the repository begins with nothing, and two candidates may
    /// begin alike.
    pub fn beginnings(&self) -> impl Iterator<Item = &str> {
        self.candidates
            .iter()
            .filter_map(|candidate| match &candidate.module {
                ModuleRef::Tree(_) => None,
                ModuleRef::Root(segments)
                | ModuleRef::Absolute(segments)
                | ModuleRef::Named(segments) => Some(segments.first().unwrap_or(&candidate.name)),
                ModuleRef::Package { name, .. } => Some(name),
            })
            .map(String::as_str)
    }

    /// The name of what it leads to: that of the first candidate of the lowest rank, or the name as
    /// written when there is no candidate.
    pub fn name(&self) -> &str {
        self.candidates
            .iter()
            .min_by_key(|candidate| candidate.rank)
            .map_or(self.written.as_str(), |candidate| candidate.name.as_str())
    }

    /// Whether it may lead to a declaration of this name.
    pub fn may_lead_to(&self, name: &str) -> bool {
        if self.candidates.is_empty() {
            return self.written == name;
        }
        self.candidates
            .iter()
            .any(|candidate| candidate.name == name)
    }
}
