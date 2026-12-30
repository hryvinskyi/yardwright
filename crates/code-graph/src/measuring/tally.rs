//! Where all references of a commit lead.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use yw_code_engine::{Engine, EngineError};
use yw_code_model::evidence::Confidence;
use yw_code_model::facts::ReferenceRole;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Language;
use yw_code_model::reader::{FileId, GraphReader, ReferenceId, Resolution};
use yw_code_model::snapshot::Revision;
use yw_code_store::Reader;

use crate::asking::Unlimited;
use crate::error::Result;
use crate::graph::Graph;
use crate::view::Fixed;

/// How many files are gone through by one reader. It remembers what each reference leads to until
/// it ends, which for a whole repository is more than has room.
const FILES_AT_ONCE: usize = 64;

/// Where the references of each language lead.
pub type Tally = BTreeMap<Language, OfLanguage>;

/// Where the references in the files of one language lead, and what in these files is none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OfLanguage {
    /// Those that call something.
    pub calls: Leads,
    /// All others.
    pub others: Leads,
    /// How many places the reader of the language left open, by reason. A name there may be no
    /// reference, as one inside a macro call or one that is made while the program runs.
    pub left_open: BTreeMap<GapReason, u64>,
}

/// Where some references lead. Each of them is counted in one of the first five numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Leads {
    /// Those with a proven definition.
    pub proven: u64,
    /// Those with definitions of which none is proven.
    pub possible: u64,
    /// Those that lead into a package whose code is not in the repository.
    pub outside: u64,
    /// Those that lead to something known which is no definition, as a module is none.
    pub no_definition: u64,
    /// Those that lead nowhere that is known.
    pub nowhere: u64,
    /// Why, for those that lead nowhere known. One that has several reasons is counted for each.
    pub reasons: BTreeMap<GapReason, u64>,
}

impl Leads {
    /// How many references there are.
    pub const fn all(&self) -> u64 {
        self.proven + self.possible + self.outside + self.no_definition + self.nowhere
    }

    fn add(&mut self, resolution: &Resolution) {
        let mut targets = resolution.targets.iter();
        let reasons: BTreeSet<GapReason> = resolution.gaps.iter().map(|gap| gap.reason).collect();
        if targets.any(|target| target.confidence == Confidence::Proven) {
            self.proven += 1;
        } else if !resolution.targets.is_empty() {
            self.possible += 1;
        } else if reasons.is_empty() && resolution.outside.is_empty() {
            self.no_definition += 1;
        } else if reasons.iter().all(|one| *one == GapReason::ExternalPackage) {
            // What only the text names outside has this one gap, since its code was not read.
            self.outside += 1;
        } else {
            self.nowhere += 1;
            for reason in reasons {
                *self.reasons.entry(reason).or_default() += 1;
            }
        }
    }
}

impl Graph {
    /// Goes through every reference of a commit. What is learned on the way is not kept.
    ///
    /// # Errors
    /// [`Error`](crate::Error) when the graph cannot be brought up to date or read.
    pub fn tally(&self, commit: &Revision) -> Result<Tally> {
        let view = Fixed::Revision(commit.clone());
        self.brought(&view)?;
        let mut tally = Tally::new();
        let mut after = None;
        loop {
            let reader = self.reader(&view)?;
            let page = reader.files(after.as_ref(), FILES_AT_ONCE);
            let page = page.map_err(EngineError::from)?;
            let engine = Engine::new(&reader, &Unlimited);
            for row in &page.rows {
                let of_language = tally.entry(row.file.language.clone()).or_default();
                of_language.add(&reader, &engine, row.file.id)?;
            }
            after = page.rows.last().map(|row| row.file.path.clone());
            if !page.more || after.is_none() {
                tally.retain(|_, language| *language != OfLanguage::default());
                return Ok(tally);
            }
        }
    }
}

impl OfLanguage {
    fn add(&mut self, reader: &Reader, engine: &Engine<'_, Reader>, file: FileId) -> Result<()> {
        let facts = reader.facts(file).map_err(EngineError::from)?;
        let Some(facts) = facts else {
            return Ok(());
        };
        for gap in &facts.gaps {
            *self.left_open.entry(gap.reason).or_default() += 1;
        }
        for reference in &facts.references {
            let leads = match reference.role {
                ReferenceRole::Call => &mut self.calls,
                ReferenceRole::Value
                | ReferenceRole::Type
                | ReferenceRole::Field
                | ReferenceRole::Import
                | ReferenceRole::Supertype
                | ReferenceRole::Macro => &mut self.others,
            };
            let local = reference.id;
            leads.add(&engine.target_of(ReferenceId { file, local })?);
        }
        Ok(())
    }
}
