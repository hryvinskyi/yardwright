//! What was there, and how closely it was looked at.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use yw_code_model::digest::Digest;
use yw_code_model::facts::{DeclarationKind, FactsVersion, GrammarVersion};
use yw_code_model::names::RelativePath;
use yw_code_model::snapshot::ResolverVersion;

use crate::address::Lines;

/// Raised with every change by which another digest would come out of the same code.
const RULES: u32 = 1;

/// How much of the code has to stay the same, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// That it is there, and what kind of thing it is.
    Exists,
    /// Every character of the lines, or of the file.
    Text,
    /// What those who use it depend on. Of a type, that of each of its members too.
    Signature,
    /// The signature and the body, without the formatting and the comments.
    Definition,
    /// What a function does by calling another one: its definition, and that of everything which those calls
    /// may run. It takes two addresses, and is no level of a single place.
    Behaviour,
}

/// A place in the code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Place {
    pub path: RelativePath,
    /// The symbol by its full name in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    pub kind: PlaceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Lines>,
}

/// What stands at a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    Directory,
    File,
    Code(DeclarationKind),
}

impl PlaceKind {
    /// How closely something of this kind is looked at when nobody says it.
    pub const fn usual_level(self) -> Level {
        match self {
            Self::Directory => Level::Exists,
            Self::File => Level::Text,
            Self::Code(kind) => match kind {
                DeclarationKind::Type
                | DeclarationKind::Interface
                | DeclarationKind::Trait
                | DeclarationKind::Enum
                | DeclarationKind::Module => Level::Signature,
                DeclarationKind::Function
                | DeclarationKind::Method
                | DeclarationKind::Field
                | DeclarationKind::Constant
                | DeclarationKind::Variant
                | DeclarationKind::Alias
                | DeclarationKind::Implementation
                | DeclarationKind::Other => Level::Definition,
            },
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::File => "file",
            Self::Code(kind) => kind.words(),
        }
    }
}

/// The rules by which a digest was made. Digests by other rules say nothing about each other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Rules(String);

impl Rules {
    /// Those for digests of bytes.
    pub(crate) fn of_bytes() -> Self {
        Self(format!("{RULES}"))
    }

    /// Those for digests of facts that this grammar gave.
    pub(crate) fn of_facts(grammar: &GrammarVersion) -> Self {
        let FactsVersion(facts) = FactsVersion::CURRENT;
        Self(format!("{RULES}, facts {facts}, {}", grammar.0))
    }

    /// Those for digests of what calls lead to, between files that these grammars read.
    pub(crate) fn of_calls(grammars: &BTreeSet<GrammarVersion>) -> Self {
        let (FactsVersion(facts), ResolverVersion(resolver)) =
            (FactsVersion::CURRENT, ResolverVersion::CURRENT);
        let grammars: Vec<&str> = grammars.iter().map(|one| one.0.as_str()).collect();
        let grammars = grammars.join(", ");
        Self(format!(
            "{RULES}, facts {facts}, resolver {resolver}, {grammars}"
        ))
    }
}

/// What was at a place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub level: Level,
    /// The digest of what the level looks at.
    pub digest: Digest,
    pub rules: Rules,
}

/// Why a place has no proof on a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoProof {
    /// The text is needed, and is not here.
    NoText,
    /// The file has no such lines.
    NoLines,
    /// A thing of this kind cannot be looked at so.
    NoSuchLevel,
}

/// A place that was found, and what was there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Located {
    pub place: Place,
    /// The digest of the whole file, and of each other file that the way to the place goes through. While
    /// it is the same, so is the code, whatever the rules. None for a directory.
    pub files: Option<Digest>,
    pub proof: Result<Proof, NoProof>,
}

/// The proof that something of this kind is there.
pub(crate) fn that_it_exists(kind: PlaceKind) -> Proof {
    Proof {
        level: Level::Exists,
        digest: Digest::of(kind.words().as_bytes()),
        rules: Rules::of_bytes(),
    }
}
