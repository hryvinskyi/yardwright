//! Candidates that are proposed, and the steps of their publication.

use reqwest::Method;
use serde::Serialize;
use serde::de::DeserializeOwned;

use yw_domain::ids::ProposalId;
use yw_domain::proposal::{
    Asking, CandidateStart, DoneOutside, Hand, ProposalWords, ProposedCandidate, PublicationFact,
    Standing,
};
use yw_domain::recipient::RecipientName;
use yw_domain::session::HostName;

use super::{Client, Empty};
use crate::api::{
    CandidateProposals, DecidedProposal, FactRecorded, LeadRequest, LiveVersion, RecordFactRequest,
    ShownProposal,
};
use crate::error::ClientError;

#[derive(Serialize)]
struct ProposeBody<'a> {
    proposed: &'a ProposedCandidate,
}

#[derive(Serialize)]
struct DeclineBody<'a> {
    why: &'a ProposalWords,
}

#[derive(Serialize)]
struct WithdrawBody<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<&'a ProposalWords>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outside: Option<&'a DoneOutside>,
}

#[derive(Serialize)]
struct BeginBody<'a> {
    #[serde(flatten)]
    lead: &'a LeadRequest,
    host: &'a HostName,
}

#[derive(Serialize)]
struct HandBody<'a> {
    hand: &'a Hand,
}

impl Client {
    /// `GET /v1/proposals`: the project's open proposals, newest first; with `all`, the closed ones too.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server without proposals; [`ClientError`].
    pub async fn proposals(&self, all: bool) -> Result<CandidateProposals, ClientError> {
        let request = self.request(Method::GET, "/v1/proposals");
        self.newer_route(self.send(request.query(&[("all", all)])).await)
    }

    /// `GET /v1/candidates/{start}/proposal`: the open proposal of the candidate whose id begins with
    /// `start`, or else the newest.
    ///
    /// # Errors
    /// `not_found` when it was not proposed; `ambiguous_candidate` when several begin so;
    /// [`ClientError::ServerTooOld`] from a server without proposals; [`ClientError`].
    pub async fn proposal_of(&self, start: &CandidateStart) -> Result<ShownProposal, ClientError> {
        let request = self.request(Method::GET, &format!("/v1/candidates/{start}/proposal"));
        self.newer_route(self.send(request).await)
    }

    /// `GET /v1/proposals/live`: the last version that worked at `recipient`, as it was proposed.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server without proposals; [`ClientError`].
    pub async fn last_live(
        &self,
        recipient: &RecipientName,
    ) -> Result<Option<ProposedCandidate>, ClientError> {
        let request = self.request(Method::GET, "/v1/proposals/live");
        let request = request.query(&[("recipient", recipient.as_str())]);
        let live: LiveVersion = self.newer_route(self.send(request).await)?;
        Ok(live.proposed)
    }

    /// `POST /v1/proposals`: proposes a candidate. One that is proposed already in the same way is answered
    /// as it is.
    ///
    /// # Errors
    /// `proposal_differs` when it is proposed with something else about it; `unknown_recipient`;
    /// `proposal_too_large`; [`ClientError::ServerTooOld`] from a server without proposals; [`ClientError`].
    pub async fn propose(
        &self,
        proposed: &ProposedCandidate,
    ) -> Result<DecidedProposal, ClientError> {
        let request = self.request(Method::POST, "/v1/proposals");
        let body = ProposeBody { proposed };
        self.newer_route(self.send_repeatable(request.json(&body)).await)
    }

    /// `POST /v1/proposals/{id}/approve`. A proposal with an approval that still counts stays as it is,
    /// whoever gave that.
    ///
    /// # Errors
    /// `not_an_approver`, `own_proposal`, `unknown_recipient`, `recipient_moved` and `proposal_closed`;
    /// [`ClientError`].
    pub async fn approve_proposal(&self, id: ProposalId) -> Result<DecidedProposal, ClientError> {
        self.step(id, "approve", &Empty {}).await
    }

    /// `POST /v1/proposals/{id}/decline`: closes the proposal.
    ///
    /// # Errors
    /// `not_an_approver`, `proposal_approved` and `proposal_closed`; [`ClientError`].
    pub async fn decline_proposal(
        &self,
        id: ProposalId,
        why: &ProposalWords,
    ) -> Result<DecidedProposal, ClientError> {
        self.step(id, "decline", &DeclineBody { why }).await
    }

    /// `POST /v1/proposals/{id}/withdraw`: closes the proposal. Once its publication began, that takes words, and
    /// what was known to be done `outside` when it was read.
    ///
    /// # Errors
    /// `not_to_withdraw`, `withdrawal_needs_words`, `publication_runs`, `publication_still_asked`,
    /// `publication_began`, `publication_went_on` and `proposal_closed`; [`ClientError`].
    pub async fn withdraw_proposal(
        &self,
        id: ProposalId,
        why: Option<&ProposalWords>,
        outside: Option<&DoneOutside>,
    ) -> Result<DecidedProposal, ClientError> {
        let body = WithdrawBody { why, outside };
        self.step(id, "withdraw", &body).await
    }

    /// `POST /v1/proposals/{id}/publication/begin`: leads the publication from the machine `host`, and learns how
    /// far it is.
    ///
    /// # Errors
    /// Why this process may not lead it: the rights, the approval, the way to publish, the recipient or
    /// another process; [`ClientError`].
    pub async fn begin_publication(
        &self,
        id: ProposalId,
        lead: &LeadRequest,
        host: &HostName,
    ) -> Result<Standing, ClientError> {
        let body = BeginBody { lead, host };
        self.step(id, "publication/begin", &body).await
    }

    /// `POST /v1/proposals/{id}/publication/beat`: says that the process still works.
    ///
    /// # Errors
    /// `publication_led_elsewhere` and `proposal_closed`; [`ClientError`].
    pub async fn beat_publication(
        &self,
        id: ProposalId,
        hand: &Hand,
    ) -> Result<Standing, ClientError> {
        self.step(id, "publication/beat", &HandBody { hand }).await
    }

    /// `POST /v1/proposals/{id}/publication/ask`: asks to call the program once.
    ///
    /// # Errors
    /// Those of [`Client::begin_publication`], `publication_led_elsewhere` and `publication_taken`;
    /// [`ClientError`].
    pub async fn ask_to_publish(
        &self,
        id: ProposalId,
        lead: &LeadRequest,
    ) -> Result<Asking, ClientError> {
        self.step(id, "publication/ask", lead).await
    }

    /// `POST /v1/proposals/{id}/publication/record`: tells what the process found out.
    ///
    /// # Errors
    /// `publication_led_elsewhere`, `publication_still_asked`, `publication_taken` and `proposal_closed`;
    /// [`ClientError`].
    pub async fn record_publication(
        &self,
        id: ProposalId,
        hand: &Hand,
        fact: &PublicationFact,
    ) -> Result<FactRecorded, ClientError> {
        let body = RecordFactRequest { hand, fact };
        self.step(id, "publication/record", &body).await
    }

    /// `POST /v1/proposals/{id}/publication/let-go`: leaves the publication to another process at once.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn let_go_of_publication(
        &self,
        id: ProposalId,
        hand: &Hand,
    ) -> Result<(), ClientError> {
        let answer: Result<Empty, _> = self
            .step(id, "publication/let-go", &HandBody { hand })
            .await;
        answer.map(|Empty {}| ())
    }

    /// Says something to a proposal. The server answers it the same when it hears it twice; one that went back
    /// to a version without proposals is named too old.
    async fn step<T: DeserializeOwned>(
        &self,
        id: ProposalId,
        step: &str,
        body: &impl Serialize,
    ) -> Result<T, ClientError> {
        let request = self.request(Method::POST, &format!("/v1/proposals/{id}/{step}"));
        self.newer_route(self.send_repeatable(request.json(body)).await)
    }
}
