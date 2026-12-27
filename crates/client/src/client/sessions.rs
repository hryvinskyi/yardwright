//! Sessions of the member: their start, their signs of life and their end.

use reqwest::Method;
use serde::Serialize;

use yw_domain::edit::ReportedEdits;
use yw_domain::ids::SessionId;
use yw_domain::report::{DayReport, MachineId};
use yw_domain::session::CheckoutToken;

use super::{Client, Empty};
use crate::api::{Heartbeat, OnBranch, RegisterSession, Session, SessionEnded};
use crate::error::ClientError;

#[derive(Serialize)]
struct HeartbeatBody<'a> {
    session_id: SessionId,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkout: Option<&'a CheckoutToken>,
    #[serde(flatten)]
    on: Option<&'a OnBranch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    machine: Option<&'a MachineId>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    reports: &'a [DayReport],
    edits: &'a ReportedEdits,
}

impl Client {
    /// `POST /v1/sessions`: registers a session, or updates the one of the same label, which keeps
    /// its id.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn register_session(
        &self,
        session: &RegisterSession,
    ) -> Result<Session, ClientError> {
        self.send_repeatable(self.request(Method::POST, "/v1/sessions").json(session))
            .await
    }

    /// `POST /v1/heartbeat`: a session's sign of life from the checkout `checkout` names, on a
    /// branch when `on` names one, carrying what the machine `machine` counted on the days of
    /// `reports` and the edits its hooks let through without asking since the last heartbeat that
    /// reported them, `edits`, which refresh the claims they were made under. A heartbeat that
    /// names no checkout records no branch.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn heartbeat(
        &self,
        session: SessionId,
        checkout: Option<&CheckoutToken>,
        on: Option<&OnBranch>,
        machine: Option<&MachineId>,
        reports: &[DayReport],
        edits: &ReportedEdits,
    ) -> Result<Heartbeat, ClientError> {
        let body = HeartbeatBody {
            session_id: session,
            checkout,
            on,
            machine,
            reports,
            edits,
        };
        self.send(self.request(Method::POST, "/v1/heartbeat").json(&body))
            .await
    }

    /// `POST /v1/sessions/{id}/end`: the caller's session ended, and every worktree hold of it and
    /// of its agents with it.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; [`ClientError`].
    pub async fn end_session(&self, session: SessionId) -> Result<SessionEnded, ClientError> {
        let request = self
            .request(Method::POST, &format!("/v1/sessions/{session}/end"))
            .json(&Empty {});
        self.newer_route(self.send_repeatable(request).await)
    }
}
