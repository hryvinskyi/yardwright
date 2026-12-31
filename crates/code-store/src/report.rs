//! What is told of a view and of the work on it.

use serde::{Deserialize, Serialize};
use yw_code_model::digest::Digest;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::{BindingSource, CoverageLevel};
use yw_code_model::snapshot::{Revision, SnapshotInputs, Version};

/// What a synchronisation did. The files of the view are those parsed, those reused and those from the
/// base.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    /// How many files the extractor read.
    pub parsed: u64,
    /// How many files have facts that this store had already.
    pub reused: u64,
    /// How many files have the facts that the base names for them.
    pub from_base: u64,
    /// How many files the view no longer holds.
    pub removed: u64,
    /// What was done anew, and why. Each reason stands there once.
    pub reanalysed: Vec<Reanalysis>,
}

/// Work that was done anew for one reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reanalysis {
    /// The reason.
    pub reason: Reason,
    /// How many files it concerned: those that were parsed for it, or whose resolutions were dropped
    /// for it. Zero when the reason held and nothing had to be done for it.
    pub files: u64,
}

/// Why something was done anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Files are new or have another content: they were parsed.
    Changed,
    /// Facts are made by other rules now: the files were parsed.
    FactsVersion,
    /// A language is read by another grammar now: its files were parsed.
    Grammar,
    /// Files are chosen by other rules now: all of them were parsed.
    Selection,
    /// Names are resolved by other rules now: all resolutions were dropped.
    Resolver,
    /// The packages are others: the resolutions that rest on them were dropped.
    Packages,
    /// Files that a build or a program outside spoke of came or went: the resolutions that rest on a pair
    /// with one of them were dropped.
    Evidence,
    /// Somebody asked for it: all files were parsed.
    Requested,
}

impl Reason {
    /// The reason as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Changed => "the files changed",
            Self::FactsVersion => "this version states more or other facts of a file",
            Self::Grammar => "the grammar of the language is another version",
            Self::Selection => "the rules by which files are chosen changed",
            Self::Resolver => "the rules by which names are resolved changed",
            Self::Packages => "the packages changed",
            Self::Evidence => "the evidence of builds covers other files",
            Self::Requested => "it was asked for",
        }
    }
}

/// What is known of a kept view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewStatus {
    /// Which code it is of.
    pub version: Version,
    /// Everything it depends on.
    pub inputs: SnapshotInputs,
    /// How many files it holds.
    pub files: u64,
    /// The last synchronisation that changed the view.
    pub last: SyncReport,
    /// The builds and the programs outside that spoke of the view, each once.
    pub witnesses: Vec<Witness>,
    /// The reports of coverage that it was told of.
    pub reports: Vec<Report>,
    /// The size of the whole store, in bytes.
    pub bytes: u64,
}

/// A build or a program outside that spoke of a view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Witness {
    /// Who it is, and by which artifact or version.
    pub source: BindingSource,
    /// The revision it saw.
    pub revision: Revision,
    /// How many files it covers with the facts that the view has of them.
    pub files: u64,
    /// How many of its pairs hold.
    pub pairs: u64,
    /// The files of the view that the artifact before this one covered and this one does not.
    pub lost: Vec<RelativePath>,
}

/// A report of coverage that a view was told of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The digest of the report.
    pub digest: Digest,
    /// The revision that was run.
    pub revision: Revision,
    /// In how many files of the view it saw a run that holds.
    pub files: u64,
    /// How many of its runs hold.
    pub runs: u64,
}

/// How well one file of a view is covered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoveredAt {
    /// The file.
    pub path: RelativePath,
    /// The language it was read as.
    pub language: Language,
    /// The highest level it reaches.
    pub level: CoverageLevel,
}

/// What became of the word of a build or of a program outside.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bound {
    /// How many of its pairs hold in the view.
    pub pairs: u64,
    /// The files of the view that the artifact before this one covered and this one does not.
    pub lost: Vec<RelativePath>,
}

/// What was deleted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pruned {
    /// How many views.
    pub views: u64,
    /// The facts of how many files.
    pub facts: u64,
}
