//! What a member asks of their machine, about a run or about how its runs work, answered by that
//! machine.

use reqwest::Method;
use serde::Serialize;

use yw_domain::ids::{RunAskId, SetupAskId};
use yw_domain::run::RunKey;
use yw_domain::run::ask::MachineAnswer;
use yw_domain::run::setup::SetupAnswer;
use yw_domain::session::CheckoutToken;

use super::{Client, Empty};
use crate::error::ClientError;

/// The body of an answer about a setup.
#[derive(Serialize)]
struct Answered<'a> {
    answer: &'a SetupAnswer,
}

impl Client {
    /// `PUT /v1/runs/{run}/asks/{ask}`: answers what this member asked of the machine of a run of
    /// theirs. Said again, it changes nothing.
    ///
    /// # Errors
    /// [`ClientError`]; the server's `not_found` when nobody waits for the answer any more.
    pub async fn answer_run_ask(
        &self,
        run: &RunKey,
        ask: RunAskId,
        answer: &MachineAnswer,
    ) -> Result<(), ClientError> {
        let request = self.request(Method::PUT, &format!("/v1/runs/{run}/asks/{ask}"));
        let answered = self.send_repeatable::<Empty>(request.json(answer)).await;
        answered.map(|Empty {}| ())
    }

    /// `PUT /v1/run-listeners/{checkout}/asks/{ask}`: answers what this member asked of how runs work
    /// in a checkout of theirs. Said again, it changes nothing.
    ///
    /// # Errors
    /// [`ClientError`]; the server's `not_found` when nobody waits for the answer any more.
    pub async fn answer_setup_ask(
        &self,
        checkout: &CheckoutToken,
        ask: SetupAskId,
        answer: &SetupAnswer,
    ) -> Result<(), ClientError> {
        let path = format!("/v1/run-listeners/{checkout}/asks/{ask}");
        let request = self.request(Method::PUT, &path).json(&Answered { answer });
        let answered = self.send_repeatable::<Empty>(request).await;
        answered.map(|Empty {}| ())
    }
}
