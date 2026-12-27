//! Claims on items: taking one, giving it up and ending it, the pull requests recorded on it, and
//! what the project's claims hold.

use reqwest::Method;

use yw_domain::ids::{ItemId, SessionId};

use super::{Client, Empty};
use crate::api::{
    ClaimRequest, Claimed, DropPrRequest, EditCheck, EditCheckRequest, Ended, EvidenceGiven,
    EvidenceRequest, Finished, NarrowRequest, Narrowed, ReviewRequest, Reviewed, Status,
    TakeOverRequest, TakenOver,
};
use crate::error::ClientError;

impl Client {
    /// `POST /v1/items/{id}/claim`: claims the item, or renews the caller's own claim.
    ///
    /// # Errors
    /// [`ClientError::Conflict`] when another member is in the way; [`ClientError`].
    pub async fn claim(&self, id: ItemId, claim: &ClaimRequest) -> Result<Claimed, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/claim"))
                .json(claim),
        )
        .await
    }

    /// `POST /v1/items/{id}/claim/narrow`: gives areas of the caller's claim up; an area another
    /// claim waited for is handed over to it.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn narrow(
        &self,
        id: ItemId,
        narrow: &NarrowRequest,
    ) -> Result<Narrowed, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/claim/narrow"))
                .json(narrow),
        )
        .await
    }

    /// `POST /v1/items/{id}/takeover`: takes over another member's stale claim. A request without a
    /// reason is sent without the field; a server before 0.1.11 refuses it, and that refusal comes
    /// back as it is.
    ///
    /// # Errors
    /// [`ClientError::Conflict`] when the claim is not stale; [`ClientError`].
    pub async fn take_over(
        &self,
        id: ItemId,
        takeover: &TakeOverRequest,
    ) -> Result<TakenOver, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/takeover"))
                .json(takeover),
        )
        .await
    }

    /// `POST /v1/items/{id}/release`: releases the caller's claim.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn release(&self, id: ItemId) -> Result<Ended, ClientError> {
        self.send(self.request(Method::POST, &format!("/v1/items/{id}/release")))
            .await
    }

    /// Releases only the working claim of the named session and claim start time.
    ///
    /// # Errors
    /// `no_claim` when the expected claim no longer exists, or a request failure.
    pub async fn release_owned(
        &self,
        id: ItemId,
        owner: &crate::api::OwnedClaim,
    ) -> Result<Ended, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/release-owned"))
                .json(owner),
        )
        .await
    }

    /// Releases a working claim only if the session first acquired it.
    ///
    /// # Errors
    /// `no_claim` when the expected acquisition cannot be confirmed, or a request failure.
    pub async fn release_acquired(
        &self,
        id: ItemId,
        session: SessionId,
    ) -> Result<Ended, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/release-owned"))
                .json(&serde_json::json!({"session_id": session})),
        )
        .await
    }

    /// `POST /v1/items/{id}/done`: completes the caller's claim, with the evidence when given.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn done(
        &self,
        id: ItemId,
        evidence: Option<&EvidenceRequest>,
    ) -> Result<Ended, ClientError> {
        let request = self.request(Method::POST, &format!("/v1/items/{id}/done"));
        let request = match evidence {
            Some(evidence) => request.json(evidence),
            None => request,
        };
        self.send(request).await
    }

    /// `POST /v1/items/{id}/evidence`: gives evidence to a completed item.
    ///
    /// # Errors
    /// [`ClientError`]; `evidence_not_accepted` for an item that is not done.
    pub async fn give_evidence(
        &self,
        id: ItemId,
        evidence: &EvidenceRequest,
    ) -> Result<EvidenceGiven, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/evidence"))
                .json(evidence),
        )
        .await
    }

    /// Completes the caller's claim with the evidence; an item that has no claim to complete
    /// takes the evidence as further proof when it is done already. An item that is neither is
    /// refused as the completion refused it.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn finish(
        &self,
        id: ItemId,
        evidence: &EvidenceRequest,
    ) -> Result<Finished, ClientError> {
        match self.done(id, Some(evidence)).await {
            Ok(ended) => Ok(Finished::Completed(Box::new(ended))),
            Err(refused) if refused.code() == "no_claim" => {
                match self.give_evidence(id, evidence).await {
                    Ok(given) => Ok(Finished::EvidenceGiven(given)),
                    Err(not_done) if not_done.code() == "evidence_not_accepted" => Err(refused),
                    Err(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// `POST /v1/items/{id}/review`: records a pull request on the caller's claim, which waits in
    /// review from then on.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn review(
        &self,
        id: ItemId,
        review: &ReviewRequest,
    ) -> Result<Reviewed, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/review"))
                .json(review),
        )
        .await
    }

    /// `POST /v1/items/{id}/review/drop`: removes a pull request the caller recorded on their
    /// claim by mistake; with none left the claim is worked on again.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn drop_pr(&self, id: ItemId, drop: &DropPrRequest) -> Result<Reviewed, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/review/drop"))
                .json(drop),
        )
        .await
    }

    /// `GET /v1/status`: live claims, stale claims and held areas.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn status(&self) -> Result<Status, ClientError> {
        self.send(self.request(Method::GET, "/v1/status")).await
    }

    /// `POST /v1/edit-check`: a verdict per path, in the order asked.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn edit_check(&self, check: &EditCheckRequest) -> Result<EditCheck, ClientError> {
        self.send(self.request(Method::POST, "/v1/edit-check").json(check))
            .await
    }

    /// `POST /v1/admin/items/{id}/force-release`: ends any member's claim on an item.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn force_release(&self, id: ItemId) -> Result<Ended, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/admin/items/{id}/force-release"))
                .json(&Empty {}),
        )
        .await
    }
}
