//! What an agent tells of a refusal it found wrong or a conflict it resolved.

use serde::{Deserialize, Serialize};

use yw_domain::paths::RelPath;
use yw_domain::repo::RepoId;
use yw_domain::report::{Feedback, FeedbackReason, RefusalId, Tally};

/// What `POST /v1/feedback` is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeedbackAbout {
    /// A refusal the agent found wrong.
    FalseRefusal {
        /// The id it was shown with.
        refusal: RefusalId,
        /// Its kind, when this machine still remembers it.
        #[serde(skip_serializing_if = "Option::is_none")]
        tally: Option<Tally>,
    },
    /// A rebase conflict the agent resolved by hand.
    Conflict {
        /// The repository.
        repo: RepoId,
        /// The file, relative to the repository's root.
        path: RelPath,
    },
}

/// `POST /v1/feedback`'s body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedbackRequest {
    /// What it is about.
    #[serde(flatten)]
    pub about: FeedbackAbout,
    /// Why.
    pub reason: FeedbackReason,
}

/// `POST /v1/feedback`'s answer: the feedback as the server kept it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackGiven {
    /// It.
    pub feedback: Feedback,
}
