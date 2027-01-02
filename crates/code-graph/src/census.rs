//! What would be read of a checkout, told before anything is.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;
use yw_code_languages::{Capabilities, LanguageEntry};
use yw_code_model::facts::GrammarVersion;
use yw_code_model::gaps::Gap;
use yw_code_model::names::Language;
use yw_code_model::packages::Package;
use yw_code_model::reader::CoverageLevel;
use yw_code_model::selection::Exclusion;
use yw_code_model::snapshot::{Layer, Revision, SelectionVersion};

/// What would be read of a checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Census {
    /// The root of the checkout.
    pub root: PathBuf,
    /// The commit. Under a staged or a working layer it is the one the changes lie on.
    pub revision: Revision,
    /// Which files over that commit.
    pub layer: Layer,
    /// The rules by which the files are chosen.
    pub selection: SelectionVersion,
    /// How many files of each language would be read.
    pub languages: BTreeMap<Language, u64>,
    /// The packages that the manifests declare.
    pub packages: Vec<Package>,
    /// The languages that can be read, whether the checkout has files of them or not.
    pub adapters: Vec<Adapter>,
    /// How much will be known of the files of each language once they are read. More is known only when
    /// the index of a build is taken in.
    pub expected: BTreeMap<Language, CoverageLevel>,
    /// How many files are left out, by the reason.
    pub excluded: BTreeMap<Exclusion, u64>,
    /// How many files nothing reads, by the ending of their names, or by the whole name when it has
    /// no ending.
    pub unread: BTreeMap<String, u64>,
    /// What is not known of the files before one is read.
    pub gaps: Vec<Gap>,
}

/// What reads one language, and what it can state of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Adapter {
    /// The language.
    pub language: Language,
    /// The version of its grammar and of its rules.
    pub grammar: GrammarVersion,
    /// Which names are called, and of what.
    pub calls: bool,
    /// The types of values, of results and of members.
    pub types: bool,
    /// What a check leaves of the type of a variable.
    pub narrowing: bool,
    /// The conditions of compilation.
    pub conditions: bool,
}

impl From<LanguageEntry> for Adapter {
    fn from(entry: LanguageEntry) -> Self {
        let Capabilities {
            calls,
            types,
            narrowing,
            conditions,
        } = entry.capabilities;
        Self {
            language: entry.language,
            grammar: entry.grammar,
            calls,
            types,
            narrowing,
            conditions,
        }
    }
}
