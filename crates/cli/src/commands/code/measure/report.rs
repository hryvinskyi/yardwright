//! The report of a measurement.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::time::Duration;

use serde::Serialize;
use yw_code_graph::Artifact;
use yw_code_graph::measuring::{Rules, Scores, Spread, Tally};
use yw_code_model::snapshot::Revision;

/// What the numbers do not cover. It stands in every report, so that no number is quoted without
/// it.
pub const NOTES: [&str; 8] = [
    "The labels are held against what stands one step from the definition. A caller that goes through a \
     trait or an interface stands two steps from the implementation, and counts as missed there.",
    "The times are taken inside the process: starting the command is not in them.",
    "The system may have the files of the store in memory, for a cold answer too.",
    "A cold answer includes opening the graph. The store holds what the questions before it in the same \
     round found out, and nothing of the question itself.",
    "Times and sizes are of answers without the code of the definitions, up to 2,000 bytes for each of \
     eight.",
    "A name inside a macro call, or one that is made while the program runs, may be no reference. Such \
     places are counted beside the references, by reason.",
    "The largest memory is of the process so far: the later number holds all of the run.",
    "A question is worked on for 60 seconds at most, where the command stops after 3 by itself.",
];

/// What was measured, and what came of it.
#[derive(Debug, Serialize)]
pub struct Report {
    pub what: What,
    pub notes: [&'static str; 8],
    /// The answers held against the labels.
    pub scores: Scores,
    /// Where all references of the commit lead, by language.
    pub references: Tally,
    pub times: Times,
    pub builds: Builds,
    pub sizes: Sizes,
    pub memory: Memory,
}

/// Which program measured which code, and where.
#[derive(Debug, Serialize)]
pub struct What {
    pub yw: &'static str,
    /// Whether the program was built without optimisation, so that its times mean nothing.
    pub debug_build: bool,
    pub system: &'static str,
    pub processor: &'static str,
    /// How many processors the program may use; none when the system does not say it.
    pub processors: Option<NonZeroUsize>,
    pub commit: Revision,
    pub questions: usize,
    pub runs: u16,
    /// The index of a build that was taken in before anything was asked.
    pub index: Option<Artifact>,
    pub rules: Rules,
}

/// How long answers took, in milliseconds.
#[derive(Debug, Serialize)]
pub struct Times {
    /// The first answer of a graph that was opened for it.
    pub cold: Option<Spread<f64>>,
    /// The same answer once more, of the same graph.
    pub warm: Option<Spread<f64>>,
    /// The questions that the limit of time ended at least once.
    pub out_of_time: BTreeSet<String>,
}

/// How long it took to read the commit.
#[derive(Debug, Serialize)]
pub struct Builds {
    pub from_nothing: Build,
    /// Once more, with nothing changed.
    pub again: Build,
    /// From the first parent of the commit; none when this clone does not have it.
    pub from_parent: Option<FromParent>,
}

#[derive(Debug, Serialize)]
pub struct FromParent {
    pub parent: Revision,
    #[serde(flatten)]
    pub build: Build,
}

#[derive(Debug, Serialize)]
pub struct Build {
    pub ms: f64,
    /// How many files were read, which are those that differ from what was kept.
    pub parsed: u64,
    /// How many files were known already.
    pub reused: u64,
}

/// In bytes.
#[derive(Debug, Serialize)]
pub struct Sizes {
    /// The store with this one commit, before any question.
    pub store: u64,
    /// The answers around definitions, as JSON.
    pub answers: Option<Spread<usize>>,
}

/// The most memory that the process had at one time, in bytes; none where the system does not say
/// it.
#[derive(Debug, Serialize)]
pub struct Memory {
    /// Until the commit was read for the first time.
    pub after_build: Option<u64>,
    /// Until the end.
    pub whole_run: Option<u64>,
}

/// Milliseconds with three digits behind the point.
pub fn milliseconds(time: Duration) -> f64 {
    (time.as_secs_f64() * 1_000_000.0).round() / 1000.0
}
