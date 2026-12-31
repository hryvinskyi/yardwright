//! What the answers of a graph are worth: questions whose answers a person labelled, how far the
//! graph agrees with the labels, and where every reference of a commit leads.
//!
//! Nothing here looks at a clock. Who asks takes the times.

mod examples;
mod reply;
mod scoring;
mod spread;
mod tally;

use std::collections::BTreeMap;

use serde::Serialize;
use yw_code_languages::Languages;
use yw_code_model::facts::{FactsVersion, GrammarVersion};
use yw_code_model::names::Language;
use yw_code_model::snapshot::ResolverVersion;
use yw_code_store::latest_layout;

pub use examples::{Around, Asks, Example, Examples, ExamplesError, Expected, Kind, Named};
pub use reply::{Reply, Told};
pub use scoring::{Finding, Group, MOST_ROOTS, Placed, Scores, Searches, Types};
pub use spread::Spread;
pub use tally::{Leads, OfLanguage, Tally};

/// The versions of everything that decides what a graph holds and answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rules {
    /// What reads each language: its grammar and its adapter.
    pub readers: BTreeMap<Language, GrammarVersion>,
    /// The rules by which facts are made.
    pub facts: FactsVersion,
    /// The rules by which names and types are resolved.
    pub resolver: ResolverVersion,
    /// The layout of the tables that they are kept in.
    pub layout: u32,
}

impl Rules {
    /// Those of this program, when it reads these languages.
    pub fn of(languages: &Languages) -> Self {
        let read = languages.census().languages.into_iter();
        Self {
            readers: read.map(|entry| (entry.language, entry.grammar)).collect(),
            facts: FactsVersion::CURRENT,
            resolver: ResolverVersion::CURRENT,
            layout: latest_layout(),
        }
    }
}
