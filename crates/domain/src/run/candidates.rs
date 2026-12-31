//! What a member asks of a checkout of theirs about its candidates, and what the checkout answers. A
//! candidate is a set of changes that a machine joins and checks together. Its records lie on that machine
//! alone, so an answer is kept nowhere on the way.

mod here;
mod lists;
mod report;
mod tail;
mod trial;
mod want;

use serde::{Deserialize, Serialize};

use crate::proposal::ProposalWords;

pub use here::{
    CandidateProcess, CandidatesHere, KeptCandidate, LackingVariables, OfferedBase,
    OfferedPublication, OfferedScenario, ProcessKind, ProcessState, RecordsPlace,
    RecordsPlaceError, Said, Scenarios, Standing, WhyCode, WhyCodeError,
};
pub use lists::{FirstOf, Picked, PickedError, ShortLine, ShortLineError};
pub use report::{
    BlockersKnown, CandidateReport, LeftOutChange, PrintedTail, ReportError, ReportedBase,
    ReportedCandidate, ReportedChange, ReportedMachine, ReportedNeed,
};
pub use tail::{OutputTail, OutputTailError};
pub use trial::{
    BrokenBy, ReportedFailure, ReportedTrial, ReportedVerdict, SearchEnd, TrialOutcome,
    TrialPurpose, Unproven,
};
pub use want::{CandidateWant, ChangePlaces, ChosenChanges, Retry};

/// What the checkout answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateAnswer {
    /// What is there.
    Here(CandidatesHere),
    /// What came of checking a candidate.
    Report(Box<CandidateReport>),
    /// What was asked for is at work, or was already under the same key.
    Began,
    /// The check was told to stop.
    Stops,
    /// No check is at work under the key: none was begun, it came to its end, or the key is that of other work.
    Over,
    /// Nothing was done, and why.
    Refused(CandidateRefusal),
}

/// Why a checkout did nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateRefusal {
    /// Nothing is kept of the candidate there.
    NoRecord,
    /// The file there has no such scenario.
    NoScenario,
    /// The candidate has no change at one of the places.
    NotAmongThem,
    /// Something is at work already that stands in the way.
    Runs,
    /// The machine got the ask too long after it was placed.
    TooLate,
    /// The file there says that nothing is published from the browser.
    NotFromBrowser,
    /// It could not be started, and why.
    NotStarted(ProposalWords),
    /// The file or the record cannot be read, and why.
    Unreadable(ProposalWords),
}
