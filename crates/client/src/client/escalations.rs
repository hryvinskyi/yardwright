//! What is put to the project's arbiters, and what a member's agent says of a refusal.

use reqwest::Method;

use super::Client;
use crate::api::{Escalated, EscalationRequest, FeedbackGiven, FeedbackRequest};
use crate::error::ClientError;

impl Client {
    /// `POST /v1/feedback`: what the member's agent says of a refusal, or of a conflict it resolved
    /// by hand.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn feedback(&self, feedback: &FeedbackRequest) -> Result<FeedbackGiven, ClientError> {
        self.send(self.request(Method::POST, "/v1/feedback").json(feedback))
            .await
    }

    /// `POST /v1/escalations`: asks the project's arbiters to settle a dispute.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn escalate(&self, escalation: &EscalationRequest) -> Result<Escalated, ClientError> {
        self.send(
            self.request(Method::POST, "/v1/escalations")
                .json(escalation),
        )
        .await
    }
}
