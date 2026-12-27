//! What a run tells of itself: where it stands, what it asked, its pull request and how that ended.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::view::PictureDigest;

/// What the server did with a report of where a run stands.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunReportTaken {
    /// The number of the report it keeps now.
    pub seq: u64,
    /// Whether that is the one just sent.
    pub taken: bool,
    /// The pictures of its story the server waits for; none from a server that keeps no pictures.
    #[serde(default)]
    pub wanted: Vec<PictureDigest>,
}

/// How far the server took a run's steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct RunStepsTaken {
    /// The number of the last one it took; the next goes on from it.
    pub after: u64,
    /// Whether it takes no more of this run.
    pub full: bool,
}

/// A durable question note or its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunNoteKind {
    /// What the run asked.
    Question,
    /// The member's response.
    Answer,
}

/// Questions the signed-in member can answer.
#[derive(Debug, Clone, Deserialize)]
pub struct RunQuestions {
    /// Questions with a recorded answer included when one is available.
    pub questions: Vec<RunQuestion>,
}

/// A question and its answer for one turn of a local run.
#[derive(Debug, Clone, Deserialize)]
pub struct RunQuestion {
    /// The work item the question belongs to.
    pub item: ItemId,
    /// The local run's key.
    pub run: String,
    /// The question's one-based turn.
    pub turn: u32,
    /// The numbered questions the run asked in this turn.
    pub question: String,
    /// The member's raw reply without the note's heading.
    pub answer: Option<String>,
}

/// The original claim and verified pull request of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunReviewIdentity {
    /// The exact pull request used for review.
    pub pr: PrRef,
    /// The claim's start time, unchanged by renewal.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
}

/// Records the pull request on the original claim, or confirms a historical handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunReviewRequest {
    /// The claim and pull request.
    #[serde(flatten)]
    pub identity: RunReviewIdentity,
    /// The expected managed owner of the primary claim. A borrowed claim has no managed owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// Its verified head branch.
    pub head: BranchName,
}

/// An observed end of the run's verified pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RunReviewEnd {
    /// The pull request merged into the observed base, with automated check evidence.
    Merged {
        /// The branch it merged into.
        base: BranchName,
        /// When the forge says the pull request merged.
        #[serde(with = "time::serde::rfc3339")]
        merged_at: OffsetDateTime,
        /// The local check evidence.
        evidence: String,
    },
    /// The pull request closed without a merge.
    Closed,
}

/// Applies the run's observed end to the original claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunSettlementRequest {
    /// The claim and pull request.
    #[serde(flatten)]
    pub identity: RunReviewIdentity,
    /// The observed end.
    #[serde(flatten)]
    pub end: RunReviewEnd,
}

/// The claim's pull request is recorded or has an authoritative end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct RunReviewAcknowledged {
    /// Whether the original handoff was confirmed.
    pub acknowledged: bool,
}

/// The outcome of a conditional settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct RunSettled {
    /// Whether this merge completed the item.
    pub completed: bool,
}
