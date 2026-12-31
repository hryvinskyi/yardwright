//! Managed runs: what their machine reports of them, and what they do on the items they work on.

use reqwest::Method;
use serde::{Deserialize, Serialize};

use yw_domain::ids::{HoldId, ItemId};
use yw_domain::run::step::RunStep;
use yw_domain::run::{RunKey, RunReport};

use super::Client;
use crate::api::{
    ClaimRequest, Claimed, HoldRecorded, Noted, PassBackRequest, PassedClaim, RunReportTaken,
    RunReviewAcknowledged, RunReviewRequest, RunSettled, RunSettlementRequest, RunStepsTaken,
    TakeOnRequest,
};
use crate::error::ClientError;

/// What a server does for runs.
#[derive(Default, Deserialize)]
struct Capabilities {
    pool: bool,
    /// One that says nothing of it does not know the sessions of runs.
    #[serde(default)]
    sessions: bool,
}

/// A turn of a run, as the requests about its question name it.
#[derive(Serialize)]
struct TurnOf<'a> {
    run: &'a str,
    turn: u32,
}

impl Client {
    /// Whether this server supports claiming with a managed run's worktree hold.
    /// # Errors
    /// [`ClientError`] when the server could not answer the capability check.
    pub async fn run_pool_supported(&self) -> Result<bool, ClientError> {
        Ok(self.run_capabilities().await?.pool)
    }

    /// Whether this server takes a wish for a new session, or for other agents, with the words to a run.
    ///
    /// # Errors
    /// [`ClientError`] when the server could not answer the capability check.
    pub async fn run_sessions_supported(&self) -> Result<bool, ClientError> {
        Ok(self.run_capabilities().await?.sessions)
    }

    /// `GET /v1/runs/capabilities`: what the server does for runs, which is nothing for one without
    /// that address.
    async fn run_capabilities(&self) -> Result<Capabilities, ClientError> {
        let answer = self
            .send(self.request(Method::GET, "/v1/runs/capabilities"))
            .await;
        match self.newer_route(answer) {
            Err(ClientError::ServerTooOld { .. }) => Ok(Capabilities::default()),
            answer => answer,
        }
    }

    /// `PUT /v1/runs/{run}`: says where a run on the caller's machine stands. Sent again, it changes
    /// nothing more.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no runs; [`ClientError`].
    pub async fn report_run(
        &self,
        run: &RunKey,
        report: &RunReport,
    ) -> Result<RunReportTaken, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::PUT, &format!("/v1/runs/{run}"))
                    .json(report),
            )
            .await;
        self.newer_route(answer)
    }

    /// Sends steps of a run of this member, in the order of their numbers; with none, asks how far
    /// they were taken.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no steps; [`ClientError`].
    pub async fn send_run_steps(
        &self,
        run: &RunKey,
        steps: &[RunStep],
    ) -> Result<RunStepsTaken, ClientError> {
        #[derive(Serialize)]
        struct Steps<'a> {
            steps: &'a [RunStep],
        }
        let answer = self
            .send_repeatable(
                self.request(Method::POST, &format!("/v1/runs/{run}/steps"))
                    .json(&Steps { steps }),
            )
            .await;
        self.newer_route(answer)
    }

    /// Claims the item with the session and worktree hold of a managed run.
    /// # Errors
    /// [`ClientError`] when ownership cannot be verified or the request fails.
    pub async fn claim_for_run(
        &self,
        id: ItemId,
        request: &ClaimRequest,
        run: &str,
    ) -> Result<Claimed, ClientError> {
        #[derive(Serialize)]
        struct RunClaim<'a> {
            #[serde(flatten)]
            claim: &'a ClaimRequest,
            run: &'a str,
        }
        let answer = self
            .send(
                self.request(Method::POST, &format!("/v1/items/{id}/claim-for-run"))
                    .json(&RunClaim {
                        claim: request,
                        run,
                    }),
            )
            .await;
        self.newer_route(answer)
    }

    /// Asks for the claim of the run's member, to go on in the pull request it recorded.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that passes no claims to runs; [`ClientError`].
    pub async fn take_on_claim(
        &self,
        id: ItemId,
        request: &TakeOnRequest,
    ) -> Result<PassedClaim, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::POST, &format!("/v1/items/{id}/claim/take-on"))
                    .json(request),
            )
            .await;
        self.newer_route(answer)
    }

    /// Gives the claim a run took on back to its member.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that passes no claims to runs; [`ClientError`].
    pub async fn pass_claim_back(
        &self,
        id: ItemId,
        request: &PassBackRequest,
    ) -> Result<PassedClaim, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::POST, &format!("/v1/items/{id}/claim/pass-back"))
                    .json(request),
            )
            .await;
        self.newer_route(answer)
    }

    /// Records or replays the needs-person hold for one run question turn.
    ///
    /// # Errors
    /// A client error if the server refuses or cannot confirm the hold.
    pub async fn hold_run_question(
        &self,
        id: ItemId,
        run: &str,
        turn: u32,
    ) -> Result<HoldRecorded, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::POST, &format!("/v1/items/{id}/run-question-hold"))
                    .json(&TurnOf { run, turn }),
            )
            .await;
        self.newer_route(answer)
    }

    /// Finds the current hold for this member's run question without paging the item.
    ///
    /// # Errors
    /// A client error if the server refuses or cannot confirm the lookup.
    pub async fn find_run_question_hold(
        &self,
        id: ItemId,
        run: &str,
        turn: u32,
    ) -> Result<Option<HoldId>, ClientError> {
        #[derive(Deserialize)]
        struct Found {
            hold: Option<HoldId>,
        }
        let answer = self
            .send::<Found>(
                self.request(Method::GET, &format!("/v1/items/{id}/run-question-hold"))
                    .query(&TurnOf { run, turn }),
            )
            .await;
        self.newer_route(answer).map(|answer| answer.hold)
    }

    /// Lists the signed-in member's pending run questions and their answers.
    ///
    /// # Errors
    /// The request could not be completed or the server does not support run questions.
    pub async fn run_questions(&self) -> Result<crate::api::RunQuestions, ClientError> {
        let answer = self
            .send(self.request(Method::GET, "/v1/run-questions"))
            .await;
        self.newer_route(answer)
    }

    /// Records or replays one unpublished note for a run's question turn.
    ///
    /// # Errors
    /// A client error if the server refuses the note or cannot confirm it.
    pub async fn note_run_turn(
        &self,
        id: ItemId,
        run: &str,
        turn: u32,
        kind: crate::api::RunNoteKind,
        text: &str,
    ) -> Result<Noted, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/notes"))
                .json(&serde_json::json!({"text": text, "run_note": {"run": run, "turn": turn, "kind": kind}})),
        )
        .await
    }

    /// Records a run's pull request only on its original claim or confirms an earlier end.
    ///
    /// # Errors
    /// A client error when the association cannot be confirmed.
    pub async fn record_run_review(
        &self,
        id: ItemId,
        review: &RunReviewRequest,
    ) -> Result<RunReviewAcknowledged, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/review/run"))
                .json(review),
        )
        .await
    }

    /// Settles only the original claim against the exact pull request.
    ///
    /// # Errors
    /// A client error when the original association or observed end cannot be confirmed.
    pub async fn settle_run_review(
        &self,
        id: ItemId,
        settlement: &RunSettlementRequest,
    ) -> Result<RunSettled, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/review/run/settle"))
                .json(settlement),
        )
        .await
    }
}
