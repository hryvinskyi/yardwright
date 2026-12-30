//! What a reviewer of a run's work decided and found, as much of it as a step keeps.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::StepText;
use crate::paths::RelPath;

/// What a reviewer decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDecision {
    /// The work may be published.
    Approve,
    /// The work goes back.
    Revise,
}

/// One thing a reviewer found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "FindingFields", into = "FindingFields")]
pub struct ReviewFinding {
    path: RelPath,
    line: u32,
    text: StepText,
}

/// Why something told as a finding of a review is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a finding names a line counted from 1 and keeps 2 KiB of its text at most")]
pub struct ReviewFindingError;

impl ReviewFinding {
    /// The most kept of its text, in bytes.
    const MAX_TEXT_BYTES: usize = StepText::GLANCE_BYTES;

    /// The file, from the repository's root.
    pub const fn path(&self) -> &RelPath {
        &self.path
    }

    /// The line, counted from 1.
    pub const fn line(&self) -> u32 {
        self.line
    }

    /// What is wrong there.
    pub const fn text(&self) -> &StepText {
        &self.text
    }

    /// How much text it holds, in bytes.
    fn held(&self) -> usize {
        self.path.as_str().len() + self.text.held()
    }
}

/// A finding as it travels.
#[derive(Serialize, Deserialize)]
struct FindingFields {
    path: RelPath,
    line: u32,
    text: StepText,
}

impl TryFrom<FindingFields> for ReviewFinding {
    type Error = ReviewFindingError;

    fn try_from(fields: FindingFields) -> Result<Self, Self::Error> {
        let FindingFields { path, line, text } = fields;
        if line == 0 || text.held() > Self::MAX_TEXT_BYTES {
            return Err(ReviewFindingError);
        }
        Ok(Self { path, line, text })
    }
}

impl From<ReviewFinding> for FindingFields {
    fn from(finding: ReviewFinding) -> Self {
        Self {
            path: finding.path,
            line: finding.line,
            text: finding.text,
        }
    }
}

/// That the person of a run asked for a review of its open pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnRequest {
    /// Whether the reviewer looked also at work that the pull request does not show.
    pub unshown: bool,
}

/// Why a review that was asked for ended without a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoReview {
    /// A person stopped it.
    Stopped,
    /// It reached a limit, of the run or of the reviewer's own time.
    Limit,
    /// The reviewer changed the work, so what it says of it does not count.
    WorkChanged,
    /// It could not be done, for this or for a reason not known here, which a newer yw may tell.
    #[serde(other)]
    Failed,
}

/// A reviewer's answer: the decision, the first findings, how many more there were, and whether the
/// person of the run asked for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ReviewFields", into = "ReviewFields")]
pub struct ReviewSaid {
    decision: ReviewDecision,
    findings: Vec<ReviewFinding>,
    left_out: u32,
    on_request: Option<OnRequest>,
}

/// Why something told as a reviewer's answer is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a step keeps 100 findings of a review at most, and 16 KiB of their paths and texts")]
pub struct ReviewSaidError;

impl ReviewSaid {
    /// The most findings kept.
    pub const MAX_FINDINGS: usize = 100;

    /// The most kept of the paths and texts of all findings together, in bytes.
    pub const MAX_BYTES: usize = 16 * 1024;

    /// What a step keeps of a review that decided `decision` and `found` these: the file, the line
    /// and what is wrong there. It keeps the beginning of a long text, and the findings up to the
    /// first one it has no room for; that one and those after it are counted. A finding at line 0,
    /// which no file has, is kept at line 1.
    pub fn of<'a>(
        decision: ReviewDecision,
        found: impl IntoIterator<Item = (RelPath, u32, &'a str)>,
    ) -> Self {
        let mut rest = found.into_iter().map(|(path, line, text)| ReviewFinding {
            path,
            line: line.max(1),
            text: StepText::glance(text),
        });
        let mut findings = Vec::new();
        let mut held = 0;
        let mut left_out: usize = 0;
        for finding in rest.by_ref() {
            held += finding.held();
            if findings.len() == Self::MAX_FINDINGS || held > Self::MAX_BYTES {
                left_out = 1;
                break;
            }
            findings.push(finding);
        }
        left_out += rest.count();
        Self {
            decision,
            findings,
            left_out: u32::try_from(left_out).unwrap_or(u32::MAX),
            on_request: None,
        }
    }

    /// The same review, as one that the person of the run asked for.
    #[must_use]
    pub fn on_request(self, request: OnRequest) -> Self {
        Self {
            on_request: Some(request),
            ..self
        }
    }

    /// What was decided.
    pub const fn decision(&self) -> ReviewDecision {
        self.decision
    }

    /// The findings kept, in the reviewer's order.
    pub fn findings(&self) -> &[ReviewFinding] {
        &self.findings
    }

    /// How many more there were after those.
    pub const fn left_out(&self) -> u32 {
        self.left_out
    }

    /// How much text the findings hold, in bytes.
    pub(super) fn held(&self) -> usize {
        self.findings.iter().map(ReviewFinding::held).sum()
    }
}

/// A review as it travels.
#[derive(Serialize, Deserialize)]
struct ReviewFields {
    decision: ReviewDecision,
    findings: Vec<ReviewFinding>,
    #[serde(default, skip_serializing_if = "is_none")]
    left_out: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on_request: Option<OnRequest>,
}

const fn is_none(left_out: &u32) -> bool {
    *left_out == 0
}

impl TryFrom<ReviewFields> for ReviewSaid {
    type Error = ReviewSaidError;

    fn try_from(fields: ReviewFields) -> Result<Self, Self::Error> {
        let ReviewFields {
            decision,
            findings,
            left_out,
            on_request,
        } = fields;
        let review = Self {
            decision,
            findings,
            left_out,
            on_request,
        };
        if review.findings.len() > Self::MAX_FINDINGS || review.held() > Self::MAX_BYTES {
            return Err(ReviewSaidError);
        }
        Ok(review)
    }
}

impl From<ReviewSaid> for ReviewFields {
    fn from(review: ReviewSaid) -> Self {
        Self {
            decision: review.decision,
            findings: review.findings,
            left_out: review.left_out,
            on_request: review.on_request,
        }
    }
}
