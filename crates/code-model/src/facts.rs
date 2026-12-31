//! What one file says by itself: what it declares, names, imports and binds, with nothing that
//! another file would have to be read for.

mod canonical;
#[cfg(test)]
mod canonical_tests;
mod check;
#[cfg(test)]
mod check_tests;
mod condition;
#[cfg(test)]
mod condition_tests;
mod declaration;
mod modules;
mod qualified;
#[cfg(test)]
mod qualified_tests;
mod reference;
mod skeleton;
#[cfg(test)]
mod skeleton_tests;

pub use canonical::{CanonicalFacts, FactsRefused};
pub use check::{FactsError, MOST_FACTS, MOST_NAME_BYTES, MOST_TEXT_BYTES};
pub use condition::Condition;
pub use declaration::{
    Attribute, Declaration, DeclarationKind, Parameter, Supertype, SupertypeRole, Visibility,
};
pub use modules::{Candidate, FileModule, ModuleRef, NameGround, NamePath};
pub use reference::{ChildModule, Import, Local, Reference, ReferenceRole, Target};
pub use skeleton::{Expansion, Skeleton, Standing};

use serde::{Deserialize, Serialize};

use crate::digest::Digest;
use crate::gaps::Gap;
use crate::names::Language;
use crate::place::LineStarts;

/// The version of the rules by which facts are made. Facts of another version are made anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FactsVersion(pub u32);

impl FactsVersion {
    /// The version of the facts that this crate describes.
    pub const CURRENT: Self = Self(3);
}

/// The version of a grammar and of the adapter that reads its trees.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GrammarVersion(pub String);

/// The id of a declaration or of a reference inside the facts of one file: its position in the list
/// it stands in, from zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LocalId(pub u32);

/// Everything one file says by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFacts {
    /// The language it was read as.
    pub language: Language,
    /// The grammar it was read by.
    pub grammar: GrammarVersion,
    /// The module it is.
    pub module: FileModule,
    /// The modules it declares and other files hold.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ChildModule>,
    /// What it declares. What holds a declaration stands before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declarations: Vec<Declaration>,
    /// What it imports.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<Import>,
    /// Where it uses a name that something else declares.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<Reference>,
    /// The local variables and parameters, at each place that binds or reads one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locals: Vec<Local>,
    /// What could not be read out of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<Gap>,
    /// The identifiers that no reference covers, such as those inside a macro call, each once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
    /// The digest of the text, when nothing but its words was read. Such a text may hold any secret, so
    /// [`FileFacts::canonical`] leaves its words out, and only the machine that read it knows them. The
    /// digest keeps the facts of two texts apart that differ in nothing but their words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<Digest>,
    /// Where its lines start.
    pub lines: LineStarts,
}

impl FileFacts {
    /// Whether the text has words that were left out of these facts.
    pub const fn lacks_words(&self) -> bool {
        self.unread.is_some() && self.words.is_empty()
    }
}
