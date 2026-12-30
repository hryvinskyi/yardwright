//! The rows that a reader gives.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::OutsideTarget;
use crate::adapter::AdapterProgram;
use crate::digest::Digest;
use crate::evidence::{Evidence, TestResult, is_false};
use crate::facts::{Condition, Declaration, FileModule, Import, LocalId, Reference};
use crate::names::{BuildId, Language, RelativePath};
use crate::place::LineStarts;
use crate::snapshot::Revision;

/// The id of a file inside one snapshot. Ids of two readers are never compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileId(pub u64);

/// The id of a declaration inside one snapshot. It stands in no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SymbolId {
    /// The file.
    pub file: FileId,
    /// The declaration in the file.
    pub local: LocalId,
}

/// The id of a reference inside one snapshot. It stands in no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ReferenceId {
    /// The file.
    pub file: FileId,
    /// The reference in the file.
    pub local: LocalId,
}

/// Some of the rows that a question has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    /// The rows.
    pub rows: Vec<T>,
    /// Whether there are more. One row with more behind it is not the only one.
    pub more: bool,
}

impl<T> Page<T> {
    /// The first `most` of the rows.
    pub fn first(rows: impl IntoIterator<Item = T>, most: usize) -> Self {
        let mut rest = rows.into_iter();
        let rows = rest.by_ref().take(most).collect();
        Self {
            rows,
            more: rest.next().is_some(),
        }
    }
}

/// What every row says of the file it is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// The id of the file.
    pub id: FileId,
    /// Its path.
    pub path: RelativePath,
    /// The digest of its bytes.
    pub content: Digest,
    /// The language it was read as.
    pub language: Language,
    /// The module it is.
    pub module: FileModule,
    /// The conditions of compilation under which its module is part of the program: those that the
    /// files above it put on it. They stand on everything in the file.
    pub conditions: Vec<Condition>,
}

/// A file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    /// The file.
    pub file: Arc<SourceFile>,
    /// The digest of its facts.
    pub facts: Digest,
    /// Where its lines start.
    pub lines: LineStarts,
}

/// A declaration and its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclarationRow {
    /// The file.
    pub file: Arc<SourceFile>,
    /// Its name with the modules and the containers inside the file.
    pub qualified: String,
    /// The declaration.
    pub declaration: Declaration,
}

impl DeclarationRow {
    /// The id of the declaration.
    pub fn id(&self) -> SymbolId {
        SymbolId {
            file: self.file.id,
            local: self.declaration.id,
        }
    }
}

/// A reference and its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceRow {
    /// The file.
    pub file: Arc<SourceFile>,
    /// The reference.
    pub reference: Reference,
}

impl ReferenceRow {
    /// The id of the reference.
    pub fn id(&self) -> ReferenceId {
        ReferenceId {
            file: self.file.id,
            local: self.reference.id,
        }
    }

    /// The id of the declaration that it stands in.
    pub fn source(&self) -> Option<SymbolId> {
        self.reference.source.map(|local| SymbolId {
            file: self.file.id,
            local,
        })
    }
}

/// An import and its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRow {
    /// The file.
    pub file: Arc<SourceFile>,
    /// The import.
    pub import: Import,
}

/// Who bound a name to its target.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingSource {
    /// The index of a build.
    Build {
        /// The build.
        build: BuildId,
        /// The program that made the index.
        indexer: String,
        /// The version of that program.
        version: String,
        /// The digest of the index. Builds that share one index are one witness, not several.
        artifact: Digest,
    },
    /// A program outside.
    Adapter {
        /// The program. In JSON its id, its version and its mark stand beside `local`.
        #[serde(flatten)]
        program: AdapterProgram,
        /// Whether it saw local files. What it said holds for exactly those files then: the store
        /// drops it with any change of the view.
        #[serde(default, skip_serializing_if = "is_false")]
        local: bool,
    },
}

/// What a build or a program outside says that a reference leads to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingTarget<T> {
    /// A declaration of the repository.
    Here(T),
    /// A declaration of a package whose code is not in the repository.
    Outside(OutsideTarget),
}

/// The word of a build or of a program outside where a reference leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// The reference.
    pub reference: ReferenceId,
    /// What it leads to.
    pub target: BindingTarget<SymbolId>,
    /// Whose word it is.
    pub source: BindingSource,
    /// The revision it was said of.
    pub revision: Revision,
}

impl Binding {
    /// The binding as evidence of a relation.
    pub fn evidence(&self) -> Evidence {
        match &self.source {
            BindingSource::Build {
                build,
                indexer,
                version,
                artifact: _,
            } => Evidence::Build {
                build: build.clone(),
                indexer: indexer.clone(),
                version: version.clone(),
                revision: self.revision.clone(),
            },
            BindingSource::Adapter { program, local } => Evidence::Adapter {
                id: program.id().clone(),
                version: program.version().to_owned(),
                revision: self.revision.clone(),
                local: *local,
            },
        }
    }
}

/// What builds said of a reference in another state of the code, from which something changed that may
/// lead it elsewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The revision that they saw.
    pub from: Revision,
    /// Whether the text that holds the reference, or one that holds what it led to, is another. A
    /// binding between such texts is not given.
    pub ends: bool,
}

/// A run of a declaration that a report of coverage saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// The declaration that ran.
    pub target: SymbolId,
    /// The digest of the report.
    pub report: Digest,
    /// The test; none when the report does not tell its tests apart.
    pub test: Option<String>,
    /// How the test ended.
    pub result: TestResult,
    /// The revision the test ran on.
    pub revision: Revision,
}

impl Observation {
    /// The observation as evidence of a relation.
    pub fn evidence(&self) -> Evidence {
        Evidence::Coverage {
            report: self.report,
            test: self.test.clone(),
            result: self.result,
            revision: self.revision.clone(),
        }
    }
}

/// How much is known of a file, the least first. Each level holds what the one before it does.
///
/// A level that is not known is refused rather than read as another one: it would weaken what
/// somebody requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageLevel {
    /// Names and places.
    Syntax,
    /// Imports and stated types too, so that a chain of them can be followed.
    Declared,
    /// A build has bound its names.
    Semantic,
}

impl CoverageLevel {
    /// The level as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Syntax => "syntax",
            Self::Declared => "declared types",
            Self::Semantic => "bound by a build",
        }
    }
}

/// How well the files of a snapshot are covered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    /// The files that were read, by language.
    pub languages: BTreeMap<Language, LanguageCoverage>,
    /// How many files were not read, because no adapter knows them or a limit left them out.
    #[serde(default)]
    pub unread: u64,
}

/// How many files of one language are covered, each counted at the highest level it reaches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageCoverage {
    /// Files known by their syntax only.
    #[serde(default)]
    pub syntax: u64,
    /// Files whose stated types are known.
    #[serde(default)]
    pub declared: u64,
    /// Files whose names a build has bound.
    #[serde(default)]
    pub semantic: u64,
}
